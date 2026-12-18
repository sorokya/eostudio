//! Incremental reload of externally changed project files (M10 C).
//!
//! The app's file watcher passes project-relative paths of files that changed on disk. Each
//! known path is re-read and applied to the in-memory [`Project`] in place: records (with their
//! attached tables), maps, quests, client files, passthrough files, schemas, the manifest,
//! `formulas.toml` and `ids.lock.toml`. Files deleted externally remove their model entry.
//! Watcher events whose disk content matches the studio's last saved snapshot for that path are
//! ignored regardless of the current model (so a delayed event from our own save never undoes an
//! in-memory edit or undo). Other paths are compared with the model and reloaded when they differ.
//! Reloading does not mark anything dirty except a repaired conflicted id lock, which is marked
//! dirty so the next save writes the canonical merged lock.

use std::collections::BTreeSet;

use thiserror::Error;

use super::{
    CLIENT_DIR, LOCK_FILE, MANIFEST_FILE, MAPS_DIR, PASSTHROUGH_DIR, Project, QUESTS_DIR,
    QuestDialect, QuestSource, SCHEMA_DIR, join,
};
use crate::formulas::{FORMULAS_FILE, Formulas};
use crate::idlock::{self, IdLock};
use crate::keys::Key;
use crate::map_model::MapDocument;
use crate::record::toml::{
    record_from_toml_with_owner_and_warnings, record_from_toml_with_warnings,
};
use crate::schema::Schema;
use crate::text::decode_cp1252;
use eostudio_quest::Catalog;

/// One model entry reloaded from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReloadChange {
    Record {
        table: String,
        key: Key,
        removed: bool,
    },
    Map {
        key: Key,
        removed: bool,
    },
    Quest {
        key: Key,
        removed: bool,
    },
    ClientFile {
        relative: String,
        removed: bool,
    },
    Passthrough {
        relative: String,
        removed: bool,
    },
    Schema {
        table: String,
    },
    Manifest,
    Lock,
    Formulas,
}

impl ReloadChange {
    /// Whether the entry was removed from the model.
    pub fn removed(&self) -> bool {
        matches!(
            self,
            Self::Record { removed: true, .. }
                | Self::Map { removed: true, .. }
                | Self::Quest { removed: true, .. }
                | Self::ClientFile { removed: true, .. }
                | Self::Passthrough { removed: true, .. }
        )
    }

    /// A short message for the Output pane.
    pub fn describe(&self) -> String {
        match self {
            Self::Record {
                table,
                key,
                removed,
            } => format!(
                "{} record {table}/{key}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::Map { key, removed } => format!(
                "{} map {key}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::Quest { key, removed } => format!(
                "{} quest {key}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::ClientFile { relative, removed } => format!(
                "{} client file {relative}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::Passthrough { relative, removed } => format!(
                "{} passthrough file {relative}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::Schema { table } => format!("Reloaded schema {table}"),
            Self::Manifest => "Reloaded eostudio.toml".to_owned(),
            Self::Lock => "Reloaded ids.lock.toml".to_owned(),
            Self::Formulas => "Reloaded formulas.toml".to_owned(),
        }
    }
}

/// A file that could not be parsed during reload; the previous model entry is kept.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{path}: {message}")]
pub struct ReloadError {
    pub path: String,
    pub message: String,
}

/// The outcome of reloading a batch of changed paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReloadReport {
    pub changes: Vec<ReloadChange>,
    /// Notes for the Output pane (currently lock repair choices).
    pub notes: Vec<String>,
    pub errors: Vec<ReloadError>,
    /// Whether a conflicted `ids.lock.toml` was repaired (the lock is marked dirty).
    pub lock_repaired: bool,
}

impl ReloadReport {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty() && self.notes.is_empty() && self.errors.is_empty()
    }

    /// Whether anything in the model changed and derived indexes need rebuilding.
    pub fn has_model_changes(&self) -> bool {
        !self.changes.is_empty() || self.lock_repaired
    }

    fn change(&mut self, change: ReloadChange) {
        self.changes.push(change);
    }

    fn error(&mut self, path: impl Into<String>, message: impl Into<String>) {
        self.errors.push(ReloadError {
            path: path.into(),
            message: message.into(),
        });
    }
}

/// Normalise a project-relative path to slash-separated form. Returns `None` for paths outside
/// the project, `.git` and `.eostudio` internals.
fn normalize_relative(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            ".git" | ".eostudio" => return None,
            other => parts.push(other),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn read_utf8(fs: &dyn super::Fs, path: &str) -> Result<String, String> {
    let bytes = fs.read(path).map_err(|error| error.to_string())?;
    String::from_utf8(bytes).map_err(|error| error.to_string())
}

impl Project {
    fn clear_record_dirty(&mut self, table: &str, key: &Key) {
        let item = (table.to_owned(), key.clone());
        self.dirty.records.remove(&item);
        self.dirty.deleted_records.remove(&item);
    }

    fn clear_map_dirty(&mut self, key: &Key) {
        self.dirty.maps.remove(key);
        self.dirty.deleted_maps.remove(key);
    }

    fn clear_quest_dirty(&mut self, key: &Key) {
        self.dirty.quests.remove(key);
        let prefix = format!("{QUESTS_DIR}/{key}.");
        self.dirty
            .deleted_quests
            .retain(|path| !path.starts_with(&prefix));
    }

    fn clear_client_dirty(&mut self, relative: &str) {
        self.dirty.client_files.remove(relative);
        self.dirty.deleted_client_files.remove(relative);
    }

    fn clear_passthrough_dirty(&mut self, relative: &str) {
        self.dirty.passthrough.remove(relative);
        self.dirty.deleted_passthrough.remove(relative);
    }

    /// Number of successful studio saves recorded on this project.
    pub fn save_generation(&self) -> u64 {
        self.save_generation
    }

    /// Whether `relative` still has disk content equal to what the studio last wrote (or deleted)
    /// for that path. Files the studio never saved never match.
    pub fn matches_saved_content(&self, fs: &dyn super::Fs, root: &str, relative: &str) -> bool {
        let Some(relative) = normalize_relative(relative) else {
            return false;
        };
        self.matches_saved_content_normalized(fs, root, &relative)
    }

    fn matches_saved_content_normalized(
        &self,
        fs: &dyn super::Fs,
        root: &str,
        relative: &str,
    ) -> bool {
        let Some(saved) = self.saved_content.get(relative) else {
            return false;
        };
        let full = join(root, relative);
        match saved {
            None => matches!(fs.exists(&full), Ok(false)),
            Some(hash) => fs
                .read(&full)
                .is_ok_and(|bytes| super::hash_bytes(&bytes) == *hash),
        }
    }

    /// Whether the project model has unsaved edits to the file at `relative`.
    pub fn has_unsaved_path(&self, relative: &str) -> bool {
        let Some(relative) = normalize_relative(relative) else {
            return false;
        };
        match relative.as_str() {
            MANIFEST_FILE => return self.dirty.manifest,
            LOCK_FILE => return self.dirty.lock,
            FORMULAS_FILE => return self.dirty.formulas,
            _ => {}
        }
        if let Some(rest) = relative.strip_prefix(&format!("{SCHEMA_DIR}/"))
            && !rest.contains('/')
            && let Some(table) = rest.strip_suffix(".toml")
        {
            return self.dirty.schemas.contains(table);
        }
        if let Some(rest) = relative.strip_prefix(&format!("{MAPS_DIR}/"))
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(key) = Key::new(stem)
        {
            return self.dirty.maps.contains(&key) || self.dirty.deleted_maps.contains(&key);
        }
        if let Some(rest) = relative.strip_prefix(&format!("{QUESTS_DIR}/"))
            && !rest.contains('/')
        {
            if let Some(stem) = rest.strip_suffix(".toml")
                && let Ok(key) = Key::new(stem)
            {
                return self.dirty.quest_meta.contains(&key)
                    || self.dirty.deleted_quest_meta.contains(&relative);
            }
            if let Some((stem, extension)) = rest.split_once('.')
                && let (Ok(key), Some(_)) =
                    (Key::new(stem), QuestDialect::from_extension(extension))
            {
                return self.dirty.quests.contains(&key)
                    || self.dirty.deleted_quests.contains(&relative);
            }
            return false;
        }
        if let Some(rest) = relative.strip_prefix(&format!("{CLIENT_DIR}/")) {
            return self.dirty.client_files.contains(rest)
                || self.dirty.deleted_client_files.contains(rest);
        }
        if let Some(rest) = relative.strip_prefix(&format!("{PASSTHROUGH_DIR}/")) {
            return self.dirty.passthrough.contains(rest)
                || self.dirty.deleted_passthrough.contains(rest);
        }
        if let Some(rest) = relative.strip_prefix("gfx/")
            && let Some((file, leaf)) = rest.split_once('/')
        {
            if leaf == "_meta.toml" {
                return self.dirty.gfx_meta.contains(file)
                    || self.dirty.deleted_gfx_meta.contains(file);
            }
            if let Some(stem) = leaf.strip_suffix(".png")
                && let Ok(id) = stem.parse::<u32>()
            {
                let key = (file.to_owned(), id);
                return self.dirty.gfx_pngs.contains(&key)
                    || self.dirty.deleted_gfx_pngs.contains(&key);
            }
            return false;
        }
        if let Some((table, rest)) = relative.split_once('/')
            && !rest.contains('/')
            && let Some(stem) = rest.strip_suffix(".toml")
            && let Ok(key) = Key::new(stem)
        {
            let item = (table.to_owned(), key);
            return self.dirty.records.contains(&item)
                || self.dirty.deleted_records.contains(&item);
        }
        false
    }

    /// Reload the listed project-relative (`/`-separated) paths from `fs` in place.
    ///
    /// Parse failures are reported in [`ReloadReport::errors`] and leave the previous model
    /// entry untouched. Paths that are unknown, under `.git`/`.eostudio`, whose disk content
    /// matches the studio's last save, or whose disk content already matches the model are
    /// ignored.
    pub fn reload_changed(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        paths: &[String],
    ) -> ReloadReport {
        self.reload_changed_impl(fs, root, paths, true)
    }

    /// Reload as explicitly requested by the user ("Reload" on a notice bar), applying disk
    /// content even if it happens to match the studio's last saved snapshot.
    pub fn reload_changed_forced(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        paths: &[String],
    ) -> ReloadReport {
        self.reload_changed_impl(fs, root, paths, false)
    }

    fn reload_changed_impl(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        paths: &[String],
        ignore_own_saves: bool,
    ) -> ReloadReport {
        let mut report = ReloadReport::default();
        let unique: BTreeSet<String> = paths
            .iter()
            .filter_map(|path| normalize_relative(path))
            .collect();
        for relative in unique {
            if ignore_own_saves && self.matches_saved_content_normalized(fs, root, &relative) {
                continue;
            }
            self.reload_one(fs, root, &relative, &mut report);
        }
        report
    }

    fn reload_one(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        relative: &str,
        report: &mut ReloadReport,
    ) {
        let full = join(root, relative);
        match relative {
            MANIFEST_FILE => self.reload_manifest(fs, &full, report),
            LOCK_FILE => self.reload_lock(fs, &full, report),
            FORMULAS_FILE => self.reload_formulas(fs, &full, report),
            _ => {
                if let Some(rest) = relative.strip_prefix(&format!("{SCHEMA_DIR}/"))
                    && !rest.contains('/')
                    && let Some(table) = rest.strip_suffix(".toml")
                {
                    self.reload_schema(fs, root, &full, table, report);
                    return;
                }
                if let Some(rest) = relative.strip_prefix(&format!("{MAPS_DIR}/"))
                    && !rest.contains('/')
                    && let Some(stem) = rest.strip_suffix(".toml")
                {
                    if let Ok(key) = Key::new(stem) {
                        self.reload_map(fs, root, key, report);
                    }
                    return;
                }
                if let Some(rest) = relative.strip_prefix(&format!("{QUESTS_DIR}/"))
                    && !rest.contains('/')
                {
                    if let Some((stem, extension)) = rest.split_once('.')
                        && let (Ok(key), Some(dialect)) =
                            (Key::new(stem), QuestDialect::from_extension(extension))
                    {
                        self.reload_quest(fs, &full, relative, key, dialect, report);
                    }
                    return;
                }
                if let Some(rest) = relative.strip_prefix(&format!("{CLIENT_DIR}/")) {
                    self.reload_client_file(fs, &full, rest, report);
                    return;
                }
                if let Some(rest) = relative.strip_prefix(&format!("{PASSTHROUGH_DIR}/")) {
                    self.reload_passthrough(fs, &full, rest, report);
                    return;
                }
                if relative.starts_with("gfx/") {
                    // Graphics PNGs and metadata are outside the M10 C reload scope.
                    return;
                }
                if let Some((table, rest)) = relative.split_once('/')
                    && !rest.contains('/')
                    && let Some(stem) = rest.strip_suffix(".toml")
                    && self.schemas.contains_key(table)
                    && let Ok(key) = Key::new(stem)
                {
                    self.reload_record(fs, root, table, key, report);
                }
            }
        }
    }

    fn reload_manifest(&mut self, fs: &dyn super::Fs, path: &str, report: &mut ReloadReport) {
        if !fs.exists(path).unwrap_or(false) {
            report.error(MANIFEST_FILE, "file was removed externally");
            return;
        }
        let result = read_utf8(fs, path)
            .and_then(|text| super::Manifest::from_toml(&text).map_err(|error| error.to_string()));
        match result {
            Ok(manifest) => {
                if manifest != self.manifest {
                    self.manifest = manifest;
                    self.dirty.manifest = false;
                    self.touch();
                    report.change(ReloadChange::Manifest);
                }
            }
            Err(error) => report.error(MANIFEST_FILE, error),
        }
    }

    fn reload_lock(&mut self, fs: &dyn super::Fs, path: &str, report: &mut ReloadReport) {
        if !fs.exists(path).unwrap_or(false) {
            report.error(LOCK_FILE, "file was removed externally");
            return;
        }
        let text = match read_utf8(fs, path) {
            Ok(text) => text,
            Err(error) => {
                report.error(LOCK_FILE, error);
                return;
            }
        };
        if idlock::has_conflict_markers(&text) {
            match idlock::repair_conflicted_lock(&text) {
                Ok(repair) => {
                    self.lock = repair.lock;
                    self.dirty.lock = true;
                    self.touch();
                    report.lock_repaired = true;
                    report
                        .notes
                        .push("Repaired conflicted ids.lock.toml".to_owned());
                    for note in repair.notes {
                        report.notes.push(note.to_string());
                    }
                    report.change(ReloadChange::Lock);
                }
                Err(error) => report.error(LOCK_FILE, error.to_string()),
            }
            return;
        }
        match IdLock::from_toml(&text) {
            Ok(lock) => {
                if lock != self.lock {
                    self.lock = lock;
                    self.dirty.lock = false;
                    self.touch();
                    report.change(ReloadChange::Lock);
                }
            }
            Err(error) => report.error(LOCK_FILE, error.to_string()),
        }
    }

    fn reload_formulas(&mut self, fs: &dyn super::Fs, path: &str, report: &mut ReloadReport) {
        if !fs.exists(path).unwrap_or(false) {
            report.error(FORMULAS_FILE, "file was removed externally");
            return;
        }
        match read_utf8(fs, path)
            .and_then(|text| Formulas::from_toml(&text).map_err(|error| error.to_string()))
        {
            Ok(formulas) => {
                if formulas != self.formulas {
                    self.formulas = formulas;
                    self.dirty.formulas = false;
                    self.touch();
                    report.change(ReloadChange::Formulas);
                }
            }
            Err(error) => report.error(FORMULAS_FILE, error),
        }
    }

    fn reload_schema(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        path: &str,
        table: &str,
        report: &mut ReloadReport,
    ) {
        if table == "strings" {
            if !fs.exists(path).unwrap_or(false) {
                report.error(
                    format!("{SCHEMA_DIR}/{table}.toml"),
                    "file was removed externally",
                );
                return;
            }
            let source = match read_utf8(fs, path) {
                Ok(source) => source,
                Err(error) => {
                    report.error(format!("{SCHEMA_DIR}/{table}.toml"), error);
                    return;
                }
            };
            let parsed = match Schema::parse(&format!("{SCHEMA_DIR}/{table}.toml"), &source, &[]) {
                Ok(schema) => schema.strings.unwrap_or_default(),
                Err(errors) => {
                    report.error(format!("{SCHEMA_DIR}/{table}.toml"), errors.to_string());
                    return;
                }
            };
            if self.string_schema == parsed
                && self.schema_files.get(table).map(Vec::as_slice) == Some(source.as_bytes())
            {
                return;
            }
            self.string_schema = parsed;
            self.schema_files
                .insert(table.to_owned(), source.into_bytes());
            self.dirty.schemas.remove(table);
            self.touch();
            report.change(ReloadChange::Schema {
                table: table.to_owned(),
            });
            return;
        }
        if table == "quests" {
            let override_text = if fs.exists(path).unwrap_or(false) {
                match read_utf8(fs, path) {
                    Ok(text) => Some(text),
                    Err(error) => {
                        report.error(format!("{SCHEMA_DIR}/{table}.toml"), error);
                        return;
                    }
                }
            } else {
                None
            };
            match Catalog::with_override(override_text.as_deref()) {
                Ok(catalog) => {
                    let changed = self.quest_catalog_override != override_text;
                    self.quest_catalog = catalog;
                    self.quest_catalog_override = override_text;
                    if changed {
                        self.touch();
                        report.change(ReloadChange::Schema {
                            table: table.to_owned(),
                        });
                    }
                }
                Err(error) => report.error(format!("{SCHEMA_DIR}/{table}.toml"), error.to_string()),
            }
            return;
        }
        if !fs.exists(path).unwrap_or(false) {
            report.error(
                format!("{SCHEMA_DIR}/{table}.toml"),
                "file was removed externally",
            );
            return;
        }
        let source = match read_utf8(fs, path) {
            Ok(source) => source,
            Err(error) => {
                report.error(format!("{SCHEMA_DIR}/{table}.toml"), error);
                return;
            }
        };
        let owner_table = toml::from_str::<toml::Value>(&source)
            .ok()
            .and_then(|value| {
                value
                    .get("attach_to")
                    .and_then(toml::Value::as_str)
                    .map(str::to_owned)
            });
        let known_tables: Vec<String> = self
            .schemas
            .keys()
            .cloned()
            .chain(std::iter::once("maps".to_owned()))
            .chain(std::iter::once("quests".to_owned()))
            .collect();
        let known_refs: Vec<&str> = known_tables.iter().map(String::as_str).collect();
        let file_label = format!("{SCHEMA_DIR}/{table}.toml");
        let parsed = match owner_table
            .as_deref()
            .and_then(|owner| self.schemas.get(owner))
        {
            Some(owner) => Schema::parse_with_owner(&file_label, &source, &known_refs, owner),
            None => Schema::parse(&file_label, &source, &known_refs),
        };
        let schema = match parsed {
            Ok(schema) => schema,
            Err(errors) => {
                report.error(file_label, errors.to_string());
                return;
            }
        };
        if self.schemas.get(table) == Some(&schema)
            && self.schema_files.get(table).map(Vec::as_slice) == Some(source.as_bytes())
        {
            return;
        }
        self.schemas.insert(table.to_owned(), schema);
        self.schema_files
            .insert(table.to_owned(), source.into_bytes());
        self.dirty.schemas.remove(table);
        self.touch();
        report.change(ReloadChange::Schema {
            table: table.to_owned(),
        });

        if table == "maps" {
            self.reparse_maps(fs, root, report);
        } else if let Some(owner) = owner_table {
            self.reparse_record_table(fs, root, &owner, report);
        } else {
            self.reparse_record_table(fs, root, table, report);
        }
    }

    fn reparse_record_table(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        table: &str,
        report: &mut ReloadReport,
    ) {
        if !self.schemas.contains_key(table) {
            return;
        }
        let mut keys: BTreeSet<Key> = self
            .tables
            .get(table)
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default();
        let dir = join(root, table);
        if let Ok(entries) = fs.list_dir(&dir) {
            for entry in entries {
                if !entry.is_dir
                    && let Some(stem) = entry.name.strip_suffix(".toml")
                    && let Ok(key) = Key::new(stem)
                {
                    keys.insert(key);
                }
            }
        }
        for key in keys {
            self.reload_record(fs, root, table, key, report);
        }
    }

    fn reparse_maps(&mut self, fs: &dyn super::Fs, root: &str, report: &mut ReloadReport) {
        let mut keys: BTreeSet<Key> = self.map_documents.keys().cloned().collect();
        let dir = join(root, MAPS_DIR);
        if let Ok(entries) = fs.list_dir(&dir) {
            for entry in entries {
                if !entry.is_dir
                    && let Some(stem) = entry.name.strip_suffix(".toml")
                    && let Ok(key) = Key::new(stem)
                {
                    keys.insert(key);
                }
            }
        }
        for key in keys {
            self.reload_map(fs, root, key, report);
        }
    }

    fn reload_record(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        table: &str,
        key: Key,
        report: &mut ReloadReport,
    ) {
        let Some(schema) = self.schemas.get(table).cloned() else {
            return;
        };
        let attached_schemas: Vec<Schema> =
            self.attached_schemas(table).into_iter().cloned().collect();
        let relative = format!("{table}/{key}.toml");
        let path = join(root, &relative);
        if !fs.exists(&path).unwrap_or(false) {
            let existed = self
                .tables
                .get_mut(table)
                .and_then(|records| records.shift_remove(&key))
                .is_some();
            let mut attached_removed = false;
            for attached in &attached_schemas {
                if let Some(owners) = self.attached.get_mut(&attached.table) {
                    attached_removed |= owners.shift_remove(&key).is_some();
                }
            }
            let dirty_had = self
                .dirty
                .records
                .contains(&(table.to_owned(), key.clone()))
                || self
                    .dirty
                    .deleted_records
                    .contains(&(table.to_owned(), key.clone()));
            self.clear_record_dirty(table, &key);
            if existed || attached_removed || dirty_had {
                self.touch();
                report.change(ReloadChange::Record {
                    table: table.to_owned(),
                    key,
                    removed: true,
                });
            }
            return;
        }
        let text = match read_utf8(fs, &path) {
            Ok(text) => text,
            Err(error) => {
                report.error(&relative, error);
                return;
            }
        };
        if schema.attach_to.is_some() {
            match record_from_toml_with_warnings(&schema, &text, &[]).map(|loaded| {
                let (record, _attached, _warnings) = loaded;
                record
            }) {
                Ok(record) => {
                    let changed = self.tables.get(table).and_then(|records| records.get(&key))
                        != Some(&record);
                    self.clear_record_dirty(table, &key);
                    if changed {
                        self.tables
                            .entry(table.to_owned())
                            .or_default()
                            .insert(key.clone(), record);
                        self.touch();
                        report.change(ReloadChange::Record {
                            table: table.to_owned(),
                            key,
                            removed: false,
                        });
                    }
                }
                Err(error) => report.error(&relative, error.to_string()),
            }
            return;
        }
        let attached_refs: Vec<&Schema> = attached_schemas.iter().collect();
        let parsed = record_from_toml_with_owner_and_warnings(&schema, &key, &text, &attached_refs);
        let (record, attached) = match parsed {
            Ok((record, attached, _warnings)) => (record, attached),
            Err(error) => {
                report.error(&relative, error.to_string());
                return;
            }
        };
        let record_same =
            self.tables.get(table).and_then(|records| records.get(&key)) == Some(&record);
        let attached_same = attached_schemas.iter().all(|attached_schema| {
            let current = self
                .attached
                .get(&attached_schema.table)
                .and_then(|owners| owners.get(&key))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let new = attached
                .iter()
                .find(|(name, _)| name == &attached_schema.table)
                .map(|(_, records)| records.as_slice())
                .unwrap_or(&[]);
            current == new
        });
        self.clear_record_dirty(table, &key);
        if record_same && attached_same {
            return;
        }
        self.tables
            .entry(table.to_owned())
            .or_default()
            .insert(key.clone(), record);
        for attached_schema in &attached_schemas {
            if let Some(owners) = self.attached.get_mut(&attached_schema.table) {
                owners.shift_remove(&key);
            }
        }
        for (attached_table, records) in attached {
            if records.is_empty() {
                continue;
            }
            self.attached
                .entry(attached_table)
                .or_default()
                .insert(key.clone(), records);
        }
        self.touch();
        report.change(ReloadChange::Record {
            table: table.to_owned(),
            key,
            removed: false,
        });
    }

    fn reload_map(&mut self, fs: &dyn super::Fs, root: &str, key: Key, report: &mut ReloadReport) {
        let relative = format!("{MAPS_DIR}/{key}.toml");
        let path = join(root, &relative);
        if !fs.exists(&path).unwrap_or(false) {
            let existed = self.map_documents.shift_remove(&key).is_some();
            let dirty_had =
                self.dirty.maps.contains(&key) || self.dirty.deleted_maps.contains(&key);
            self.clear_map_dirty(&key);
            if existed || dirty_had {
                self.touch();
                report.change(ReloadChange::Map { key, removed: true });
            }
            return;
        }
        let text = match read_utf8(fs, &path) {
            Ok(text) => text,
            Err(error) => {
                report.error(&relative, error);
                return;
            }
        };
        let Some(schema) = self.schemas.get("maps").cloned() else {
            report.error(&relative, "missing schema table `maps`");
            return;
        };
        match MapDocument::from_toml(&schema, &text) {
            Ok(map) => {
                let changed = self.map_documents.get(&key) != Some(&map);
                self.clear_map_dirty(&key);
                if changed {
                    self.map_documents.insert(key.clone(), map);
                    self.touch();
                    report.change(ReloadChange::Map {
                        key,
                        removed: false,
                    });
                }
            }
            Err(error) => report.error(&relative, error.to_string()),
        }
    }

    fn reload_quest(
        &mut self,
        fs: &dyn super::Fs,
        path: &str,
        relative: &str,
        key: Key,
        dialect: QuestDialect,
        report: &mut ReloadReport,
    ) {
        if !fs.exists(path).unwrap_or(false) {
            let existed = self
                .quests
                .get(&key)
                .is_some_and(|source| source.dialect == dialect);
            if existed {
                self.quests.shift_remove(&key);
                self.clear_quest_dirty(&key);
                self.touch();
                report.change(ReloadChange::Quest { key, removed: true });
            }
            return;
        }
        let bytes = match fs.read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                report.error(relative, error.to_string());
                return;
            }
        };
        let source = QuestSource {
            dialect,
            text: decode_cp1252(&bytes),
        };
        let changed = self.quests.get(&key) != Some(&source);
        self.clear_quest_dirty(&key);
        if changed {
            self.quests.insert(key.clone(), source);
            self.touch();
            report.change(ReloadChange::Quest {
                key,
                removed: false,
            });
        }
    }

    fn reload_client_file(
        &mut self,
        fs: &dyn super::Fs,
        path: &str,
        relative: &str,
        report: &mut ReloadReport,
    ) {
        if !fs.exists(path).unwrap_or(false) {
            let existed = self.client_files.shift_remove(relative).is_some();
            let dirty_had = self.dirty.client_files.contains(relative)
                || self.dirty.deleted_client_files.contains(relative);
            self.clear_client_dirty(relative);
            if existed || dirty_had {
                self.touch();
                report.change(ReloadChange::ClientFile {
                    relative: relative.to_owned(),
                    removed: true,
                });
            }
            return;
        }
        match fs.read(path) {
            Ok(bytes) => {
                let changed = self.client_files.get(relative) != Some(&bytes);
                self.clear_client_dirty(relative);
                if changed {
                    self.client_files.insert(relative.to_owned(), bytes);
                    self.touch();
                    report.change(ReloadChange::ClientFile {
                        relative: relative.to_owned(),
                        removed: false,
                    });
                }
            }
            Err(error) => report.error(format!("{CLIENT_DIR}/{relative}"), error.to_string()),
        }
    }

    fn reload_passthrough(
        &mut self,
        fs: &dyn super::Fs,
        path: &str,
        relative: &str,
        report: &mut ReloadReport,
    ) {
        if !fs.exists(path).unwrap_or(false) {
            let existed = self.passthrough.shift_remove(relative).is_some();
            let dirty_had = self.dirty.passthrough.contains(relative)
                || self.dirty.deleted_passthrough.contains(relative);
            self.clear_passthrough_dirty(relative);
            if existed || dirty_had {
                self.touch();
                report.change(ReloadChange::Passthrough {
                    relative: relative.to_owned(),
                    removed: true,
                });
            }
            return;
        }
        match fs.read(path) {
            Ok(bytes) => {
                let changed = self.passthrough.get(relative) != Some(&bytes);
                self.clear_passthrough_dirty(relative);
                if changed {
                    self.passthrough.insert(relative.to_owned(), bytes);
                    self.touch();
                    report.change(ReloadChange::Passthrough {
                        relative: relative.to_owned(),
                        removed: false,
                    });
                }
            }
            Err(error) => {
                report.error(format!("{PASSTHROUGH_DIR}/{relative}"), error.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{Fs, MemoryFs, Project, blank_record};
    use crate::record::Value;

    fn key(name: &str) -> Key {
        Key::new(name).expect("valid key")
    }

    fn path(name: &str) -> String {
        format!("proj/{name}")
    }

    #[test]
    fn external_record_edit_add_delete_and_own_save_ignored() {
        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Reload Test", "0.3.x").unwrap();
        let schema = project.schema("items").unwrap().clone();
        for (name, id) in [("sword", 1), ("shield", 2)] {
            let mut record = blank_record(&schema);
            record.insert("name".into(), Value::Str(name.to_owned()));
            project.insert_record("items", key(name), record);
            project
                .lock
                .insert_if_missing("items", key(name), id)
                .unwrap();
        }
        project.mark_lock_dirty();
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();
        assert!(!project.is_dirty());

        // External edit of an existing record is applied in place without marking dirty.
        let old = String::from_utf8(fs.read(&path("items/sword.toml")).unwrap()).unwrap();
        let edited = old.replace("\"sword\"", "\"external sword\"");
        assert_ne!(old, edited);
        fs.write(&path("items/sword.toml"), edited.as_bytes())
            .unwrap();
        let report = project.reload_changed(&fs, "proj", &["items/sword.toml".to_owned()]);
        assert_eq!(report.errors, Vec::new());
        assert_eq!(
            report.changes,
            vec![ReloadChange::Record {
                table: "items".to_owned(),
                key: key("sword"),
                removed: false,
            }]
        );
        assert_eq!(
            project.tables["items"][&key("sword")].get("name"),
            Some(&Value::Str("external sword".to_owned()))
        );
        assert!(!project.is_dirty());
        let revision = project.revision();

        // Same content again (or the studio's own save) is ignored.
        let report = project.reload_changed(&fs, "proj", &["items/sword.toml".to_owned()]);
        assert!(report.changes.is_empty());
        assert_eq!(project.revision(), revision);

        // Studio edit -> save writes the file; the watcher event for our own save is ignored
        // even when the in-memory model has since changed (for example an undo).
        let record = project.record_mut("items", &key("sword")).unwrap();
        record.insert("name".into(), Value::Str("studio sword".to_owned()));
        project.save(&fs, "proj").unwrap();
        assert_eq!(project.save_generation(), 1);
        let report = project.reload_changed(&fs, "proj", &["items/sword.toml".to_owned()]);
        assert!(report.changes.is_empty());
        assert!(report.errors.is_empty());
        assert_eq!(
            project.tables["items"][&key("sword")].get("name"),
            Some(&Value::Str("studio sword".to_owned()))
        );
        let record = project.record_mut("items", &key("sword")).unwrap();
        record.insert("name".into(), Value::Str("undone sword".to_owned()));
        let revision = project.revision();
        let report = project.reload_changed(&fs, "proj", &["items/sword.toml".to_owned()]);
        assert!(report.changes.is_empty(), "{report:?}");
        assert_eq!(project.revision(), revision);
        assert_eq!(
            project.tables["items"][&key("sword")].get("name"),
            Some(&Value::Str("undone sword".to_owned())),
            "delayed own-save event does not overwrite later memory changes"
        );

        // Externally added record: build canonical TOML through a temporary clone, save only
        // the new file into the same temp tree, then reload it into the real project.
        let mut scratch = project.clone();
        let mut added = blank_record(&schema);
        added.insert("name".into(), Value::Str("Fresh".to_owned()));
        scratch.insert_record("items", key("added"), added);
        scratch.save(&fs, "proj").unwrap();
        let report = project.reload_changed(&fs, "proj", &["items/added.toml".to_owned()]);
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            project.tables["items"][&key("added")].get("name"),
            Some(&Value::Str("Fresh".to_owned()))
        );

        // Externally deleted record removes it from the model.
        fs.remove_file(&path("items/added.toml")).unwrap();
        let report = project.reload_changed(&fs, "proj", &["items/added.toml".to_owned()]);
        assert_eq!(
            report.changes,
            vec![ReloadChange::Record {
                table: "items".to_owned(),
                key: key("added"),
                removed: true,
            }]
        );
        assert!(!project.tables["items"].contains_key(&key("added")));
    }

    #[test]
    fn external_quest_client_and_map_delete_reload() {
        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Reload Other", "0.3.x").unwrap();
        let quest_key = key("intro");
        project.insert_quest(
            quest_key.clone(),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project.insert_client_file("help/index.txt".to_owned(), b"hello\n".to_vec());
        if let Some(schema) = project.schema("maps").cloned() {
            project.insert_map_document(key("test_map"), MapDocument::empty(&schema));
        }
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();

        fs.write(
            &path("quests/intro.oqf"),
            b"state Start\n{\n\taction End()\n}\n",
        )
        .unwrap();
        let report = project.reload_changed(&fs, "proj", &["quests/intro.oqf".to_owned()]);
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            project.quests[&quest_key].text,
            "state Start\n{\n\taction End()\n}\n"
        );

        fs.write(&path("client/help/index.txt"), b"changed\n")
            .unwrap();
        let report = project.reload_changed(&fs, "proj", &["client/help/index.txt".to_owned()]);
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            project
                .client_files
                .get("help/index.txt")
                .map(Vec::as_slice),
            Some(b"changed\n".as_slice())
        );

        // Deleting the quest, client file and map removes their model entries.
        fs.remove_file(&path("quests/intro.oqf")).unwrap();
        fs.remove_file(&path("client/help/index.txt")).unwrap();
        let mut paths = vec![
            "quests/intro.oqf".to_owned(),
            "client/help/index.txt".to_owned(),
        ];
        if project.map_documents.contains_key(&key("test_map")) {
            fs.remove_file(&path("maps/test_map.toml")).unwrap();
            paths.push("maps/test_map.toml".to_owned());
        }
        let report = project.reload_changed(&fs, "proj", &paths);
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(project.quests.get(&quest_key).is_none());
        assert!(project.client_files.get("help/index.txt").is_none());
        assert!(project.map_documents.get(&key("test_map")).is_none());
    }

    #[test]
    fn conflicted_lock_repairs_on_load_and_reload_with_expected_ids() {
        let conflicted_three_way = "\
<<<<<<< HEAD
[items]
base_sword = 1
other_sword = 2
_high_water = 2
||||||| base
[items]
base_sword = 1
_high_water = 1
=======
[items]
base_sword = 1
their_sword = 2
_high_water = 2
>>>>>>> feature
";
        let repair = idlock::repair_conflicted_lock(conflicted_three_way).unwrap();
        assert_eq!(repair.notes.len(), 1);
        let items = repair.lock.table("items").unwrap();
        assert_eq!(items.id_of(&key("base_sword")), Some(1));
        assert_eq!(items.id_of(&key("other_sword")), Some(2));
        assert_eq!(items.id_of(&key("their_sword")), Some(3));
        assert_eq!(items.high_water(), 3);
        assert!(!idlock::has_conflict_markers(&repair.lock.to_toml()));

        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Lock Repair", "0.3.x").unwrap();
        project.save(&fs, "proj").unwrap();
        fs.write(&path("ids.lock.toml"), conflicted_three_way.as_bytes())
            .unwrap();

        // Repaired on open, reported in load notes and marked dirty.
        let loaded = Project::load(&fs, "proj").unwrap();
        assert!(loaded.is_dirty());
        assert!(
            loaded
                .load_notes
                .iter()
                .any(|note| note.contains("Repaired conflicted ids.lock.toml")),
            "{:?}",
            loaded.load_notes
        );
        let items = loaded.lock.table("items").unwrap();
        assert_eq!(items.id_of(&key("other_sword")), Some(2));
        assert_eq!(items.id_of(&key("their_sword")), Some(3));
        assert_eq!(items.high_water(), 3);

        // Repaired on reload, marks the lock dirty and reports the merge choices.
        let mut project = Project::from_preset("0.3.x", "Lock Reload", "0.3.x").unwrap();
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();
        assert!(!project.is_dirty());
        fs.write(&path("ids.lock.toml"), conflicted_three_way.as_bytes())
            .unwrap();
        let report = project.reload_changed(&fs, "proj", &["ids.lock.toml".to_owned()]);
        assert!(report.lock_repaired);
        assert!(!report.notes.is_empty());
        assert!(project.is_dirty());
        let items = project.lock.table("items").unwrap();
        assert_eq!(items.id_of(&key("base_sword")), Some(1));
        assert_eq!(items.id_of(&key("other_sword")), Some(2));
        assert_eq!(items.id_of(&key("their_sword")), Some(3));
        assert_eq!(items.high_water(), 3);

        // Saving writes a clean canonical lock.
        project.save(&fs, "proj").unwrap();
        let text = String::from_utf8(fs.read(&path("ids.lock.toml")).unwrap()).unwrap();
        assert!(!idlock::has_conflict_markers(&text));
        assert_eq!(text, project.lock.to_toml());
    }
}
