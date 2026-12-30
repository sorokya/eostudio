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

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

use super::{
    CLIENT_DIR, GFX_DIR, LOCK_FILE, MANIFEST_FILE, MAPS_DIR, OUTSIDE_LINK_MESSAGE, PASSTHROUGH_DIR,
    Project, ProjectError, QUESTS_DIR, QuestDialect, QuestSource, SCHEMA_DIR, join,
    path_is_outside,
};
use crate::client_tables::{CLIENT_TABLES_FILE, ClientTables};
use crate::formulas::{FORMULAS_FILE, Formulas};
use crate::gui::GUI_DIR;
use crate::idlock::{self, IdLock};
use crate::keys::Key;
use crate::map_model::MapDocument;
use crate::record::toml::{
    record_from_toml_with_owner_and_warnings, record_from_toml_with_warnings,
};
use crate::schema::Schema;
use crate::text::decode_cp1252;
use eostudio_quest::Catalog;

/// One item in a recovery snapshot: project-relative path, bytes (`None` for a
/// restored deletion), the disk baseline hash when the snapshot was taken and
/// whether the bytes are UTF-8 quest text that Windows-1252 could not encode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryRestoreItem {
    pub path: String,
    pub bytes: Option<Vec<u8>>,
    pub base_hash: Option<String>,
    pub utf8: bool,
}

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
    QuestMeta {
        key: Key,
        removed: bool,
    },
    GfxBitmap {
        file: String,
        id: u32,
        removed: bool,
    },
    GfxMeta {
        file: String,
    },
    GfxLayers {
        file: String,
        entry_id: u32,
        resource: u32,
        slice: usize,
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
    ClientTables,
    GuiFile {
        relative: String,
        removed: bool,
    },
}

impl ReloadChange {
    /// Whether the entry was removed from the model.
    pub fn removed(&self) -> bool {
        matches!(
            self,
            Self::Record { removed: true, .. }
                | Self::Map { removed: true, .. }
                | Self::Quest { removed: true, .. }
                | Self::QuestMeta { removed: true, .. }
                | Self::GfxBitmap { removed: true, .. }
                | Self::GfxLayers { removed: true, .. }
                | Self::ClientFile { removed: true, .. }
                | Self::Passthrough { removed: true, .. }
                | Self::GuiFile { removed: true, .. }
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
            Self::QuestMeta { key, removed } => format!(
                "{} quest metadata {key}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::GfxBitmap { file, id, removed } => format!(
                "{} graphics bitmap {file}/{id}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
            Self::GfxMeta { file } => format!("Reloaded graphics metadata {file}"),
            Self::GfxLayers {
                file,
                entry_id: _,
                resource: _,
                slice: _,
                removed,
            } => format!(
                "{} frame layers in {file}",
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
            Self::ClientTables => "Reloaded gfx/client_tables.toml".to_owned(),
            Self::GuiFile { relative, removed } => format!(
                "{} GUI file {relative}",
                if *removed { "Removed" } else { "Reloaded" }
            ),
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
    /// Paths whose disk content was actually loaded into the model. Used to
    /// clear document undo/unsaved state only when something really reloaded.
    pub reloaded_paths: Vec<String>,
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

/// An overlay filesystem used to restore recovery snapshots: listed paths
/// read from the snapshot (or report as deleted) while everything else falls
/// through to the real filesystem.
struct RecoveryFs<'a> {
    inner: &'a dyn super::Fs,
    root: &'a str,
    files: &'a BTreeMap<String, Option<Vec<u8>>>,
}

impl RecoveryFs<'_> {
    fn key<'a>(&self, path: &'a str) -> Option<&'a str> {
        if self.root.is_empty() {
            return Some(path);
        }
        path.strip_prefix(&format!("{}/", self.root))
    }
}

impl super::Fs for RecoveryFs<'_> {
    fn read(&self, path: &str) -> Result<Vec<u8>, super::FsError> {
        if let Some(key) = self.key(path)
            && let Some(value) = self.files.get(key)
        {
            return match value {
                Some(bytes) => Ok(bytes.clone()),
                None => Err(super::FsError::not_found(path)),
            };
        }
        self.inner.read(path)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), super::FsError> {
        self.inner.write(path, bytes)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), super::FsError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &str) -> Result<Vec<super::DirEntry>, super::FsError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &str) -> Result<bool, super::FsError> {
        if let Some(key) = self.key(path)
            && let Some(value) = self.files.get(key)
        {
            return Ok(value.is_some());
        }
        self.inner.exists(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), super::FsError> {
        self.inner.remove_file(path)
    }

    fn link_status(&self, root: &str, path: &str) -> Result<super::LinkStatus, super::FsError> {
        self.inner.link_status(root, path)
    }

    fn path_outside_root(&self, root: &str, path: &str) -> Result<bool, super::FsError> {
        self.inner.path_outside_root(root, path)
    }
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

    fn note_broken_file(&mut self, relative: &str, text: Option<&str>, message: &str) {
        let broken = super::broken_from_message(relative, text.unwrap_or(""), message);
        self.broken_files.insert(relative.to_owned(), broken);
        self.touch();
    }

    /// Number of successful studio saves recorded on this project.
    pub fn save_generation(&self) -> u64 {
        self.save_generation
    }

    /// Whether the file now on disk is the same content as (or absence of)
    /// what the app last saw for this path. Compares content hashes, never
    /// timestamps, and asks only the single seen-content map.
    pub fn matches_seen_content(&self, fs: &dyn super::Fs, root: &str, relative: &str) -> bool {
        let Some(relative) = normalize_relative(relative) else {
            return false;
        };
        self.matches_seen_content_normalized(fs, root, &relative)
    }

    fn matches_seen_content_normalized(
        &self,
        fs: &dyn super::Fs,
        root: &str,
        relative: &str,
    ) -> bool {
        let Some(expected) = self.seen_content.value(relative) else {
            return false;
        };
        let full = join(root, relative);
        match expected {
            None => matches!(fs.exists(&full), Ok(false)),
            Some(hash) => fs
                .read(&full)
                .is_ok_and(|bytes| super::hash_bytes(&bytes) == hash),
        }
    }

    /// Records what the real disk holds before a handled reload reads it:
    /// content hash when readable, or absent when the file is gone. If the
    /// file changes between this read and the reload, the newer bytes are not
    /// marked as seen, so a later event still reports the change. Parse errors
    /// likewise leave the bytes that failed to parse recorded as seen, so a
    /// later restore is compared against them.
    fn remember_seen_disk(&self, fs: &dyn super::Fs, root: &str, relative: &str) {
        let full = join(root, relative);
        match fs.read(&full) {
            Ok(bytes) => self
                .seen_content
                .set(relative, Some(super::hash_bytes(&bytes))),
            Err(super::FsError::NotFound { .. }) => self.seen_content.set(relative, None),
            Err(_) => {
                if matches!(fs.exists(&full), Ok(false)) {
                    self.seen_content.set(relative, None);
                }
            }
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
            CLIENT_TABLES_FILE => {
                return self.dirty.client_tables
                    || (self.client_tables_missing && !self.dirty.is_empty());
            }
            _ => {}
        }
        if self.dirty.gfx_layer_files.contains(&relative)
            || self.dirty.deleted_gfx_layer_files.contains(&relative)
        {
            return true;
        }
        if let Some(rest) = relative.strip_prefix(&format!("{GUI_DIR}/")) {
            return self.dirty.gui_files.contains(rest)
                || self.dirty.deleted_gui_files.contains(rest);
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
        self.reload_changed_impl(fs, root, paths, true, true, true)
    }

    /// Reload as explicitly requested by the user ("Reload" on a notice bar), applying disk
    /// content even if it happens to match the studio's last saved snapshot.
    pub fn reload_changed_forced(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        paths: &[String],
    ) -> ReloadReport {
        self.reload_changed_impl(fs, root, paths, false, true, true)
    }

    /// Model file paths below `prefix` (a project-relative path ending in `/`).
    /// Only the model bucket that can live under the folder is searched, so
    /// checking a graphics file path does not walk every record in the project.
    fn known_paths_under(&self, prefix: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut add = |path: String| {
            if path.starts_with(prefix) {
                out.insert(path);
            }
        };
        // Broken files can live under any folder, including folders whose
        // model bucket returns early below.
        for path in self.broken_files.keys() {
            add(path.clone());
        }
        let rest = prefix.strip_suffix('/').unwrap_or(prefix);
        if rest == GUI_DIR || rest.starts_with(&format!("{GUI_DIR}/")) {
            for relative in self.gui.file_paths() {
                add(format!("{GUI_DIR}/{relative}"));
            }
            return out;
        }
        if rest == GFX_DIR || rest.starts_with(&format!("{GFX_DIR}/")) {
            add(CLIENT_TABLES_FILE.to_owned());
            let after = rest.strip_prefix(&format!("{GFX_DIR}/")).unwrap_or("");
            let (file_filter, tail) = if rest == GFX_DIR {
                (None, None)
            } else {
                match after.split_once('/') {
                    Some((file, tail)) => (Some(file), Some(tail)),
                    None => (Some(after), None),
                }
            };
            // Ordinary graphics files live directly under `gfx/<file>/`; only
            // a prefix at the folder or file level can contain them.
            if tail.is_none() {
                let files: Vec<(&String, &super::graphics::GfxFile)> = match file_filter {
                    Some(file) => self
                        .graphics
                        .files
                        .get_key_value(file)
                        .map(|(file, gfx)| vec![(file, gfx)])
                        .unwrap_or_default(),
                    None => self.graphics.files.iter().collect(),
                };
                for (file, gfx) in files {
                    add(format!("{GFX_DIR}/{file}/_meta.toml"));
                    for id in gfx.bitmaps.keys() {
                        add(format!("{GFX_DIR}/{file}/{id}.png"));
                    }
                }
            }
            // Per-frame paint layers live under `gfx/<file>/layers/...`.
            let layers_file = match (rest == GFX_DIR, file_filter, tail) {
                (true, _, _) => Some(None),
                (false, Some(file), None) => Some(Some(file)),
                (false, Some(file), Some(tail))
                    if tail == "layers" || tail.starts_with("layers/") =>
                {
                    Some(Some(file))
                }
                _ => None,
            };
            if let Some(file_filter) = layers_file {
                for (key, frame) in &self.gfx_layers {
                    if file_filter.is_some_and(|file| key.file != file) {
                        continue;
                    }
                    for path in crate::gfx_layers::layer_stack_paths(key, frame.layers.len()) {
                        add(path);
                    }
                }
            }
            return out;
        }
        if rest == CLIENT_DIR || rest.starts_with(&format!("{CLIENT_DIR}/")) {
            for relative in self.client_files.keys() {
                add(format!("{CLIENT_DIR}/{relative}"));
            }
            return out;
        }
        if rest == PASSTHROUGH_DIR || rest.starts_with(&format!("{PASSTHROUGH_DIR}/")) {
            for relative in self.passthrough.keys() {
                add(format!("{PASSTHROUGH_DIR}/{relative}"));
            }
            return out;
        }
        if rest == MAPS_DIR || rest.starts_with(&format!("{MAPS_DIR}/")) {
            if rest == MAPS_DIR {
                for key in self.map_documents.keys() {
                    add(format!("{MAPS_DIR}/{key}.toml"));
                }
            }
            return out;
        }
        if rest == QUESTS_DIR || rest.starts_with(&format!("{QUESTS_DIR}/")) {
            if rest == QUESTS_DIR {
                for (key, source) in &self.quests {
                    add(format!("{QUESTS_DIR}/{key}.{}", source.dialect.extension()));
                }
                for key in self.quest_meta.keys() {
                    add(format!("{QUESTS_DIR}/{key}.toml"));
                }
            }
            return out;
        }
        if rest == SCHEMA_DIR || rest.starts_with(&format!("{SCHEMA_DIR}/")) {
            if rest == SCHEMA_DIR {
                for table in self.schemas.keys().chain(self.schema_files.keys()) {
                    add(format!("{SCHEMA_DIR}/{table}.toml"));
                }
            }
            return out;
        }
        // Top-level model items live directly under the project root.
        if !rest.contains('/') {
            for path in [MANIFEST_FILE, LOCK_FILE, FORMULAS_FILE] {
                add(path.to_owned());
            }
        }
        // Record tables: `records/<key>.toml`; a deeper folder contains none.
        if !rest.contains('/')
            && let Some(records) = self.tables.get(rest)
        {
            for key in records.keys() {
                add(format!("{rest}/{key}.toml"));
            }
        }
        out
    }

    fn reload_changed_impl(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        paths: &[String],
        ignore_own_saves: bool,
        refresh_clean: bool,
        track_seen: bool,
    ) -> ReloadReport {
        let mut report = ReloadReport::default();
        let mut unique: BTreeSet<String> = BTreeSet::new();
        for path in paths {
            let Some(relative) = normalize_relative(path) else {
                continue;
            };
            let full = join(root, &relative);
            // A folder is not a project file. Writing a file makes Windows report its folder
            // as changed too, which must not be read (or rejected as "access denied").
            if fs.list_dir(&full).is_ok() {
                continue;
            }
            // A deleted or renamed folder is gone on disk, so its own path is not a known
            // file. Expand it to the model files beneath it so they are removed.
            let descendants = self.known_paths_under(&format!("{relative}/"));
            if !descendants.is_empty() {
                unique.extend(descendants);
            } else {
                unique.insert(relative);
            }
        }
        let mut any_changes = false;
        let mut gfx_meta_cache: BTreeMap<
            String,
            Result<Option<super::graphics::GfxMetaFile>, ProjectError>,
        > = BTreeMap::new();
        for relative in unique {
            let full = join(root, &relative);
            if path_is_outside(fs, root, &full) {
                self.note_broken_file(&relative, None, OUTSIDE_LINK_MESSAGE);
                report.error(relative, OUTSIDE_LINK_MESSAGE.to_owned());
                continue;
            }
            if ignore_own_saves && self.matches_seen_content_normalized(fs, root, &relative) {
                continue;
            }
            let changes_before = report.changes.len();
            let errors_before = report.errors.len();
            let repaired_before = report.lock_repaired;
            if track_seen {
                self.remember_seen_disk(fs, root, &relative);
            }
            self.reload_one(fs, root, &relative, &mut report, &mut gfx_meta_cache);
            if report.errors.len() == errors_before
                && (report.changes.len() > changes_before
                    || (report.lock_repaired && !repaired_before))
            {
                report.reloaded_paths.push(relative);
                any_changes = true;
            }
        }
        if any_changes && refresh_clean {
            self.refresh_clean_after_reload(fs, root, &report);
        }
        report
    }

    /// Applies a recovery snapshot as unsaved edits. Present items are parsed
    /// into the model and marked dirty; deleted items are removed from the
    /// model and marked as deleted. The disk baseline for each restored item is
    /// reset to the hash it had when the recovery snapshot was taken, so Save
    /// still asks with "Changed on Disk" if the file changed in the meantime.
    pub fn restore_recovery(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        items: &[RecoveryRestoreItem],
    ) -> ReloadReport {
        let mut report = ReloadReport::default();
        let mut overlay: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let mut layer_items: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
        let mut utf8_quests: Vec<(String, Key, QuestDialect, String)> = Vec::new();
        for item in items {
            let Some(relative) = normalize_relative(&item.path) else {
                continue;
            };
            if crate::gfx_layers::parse_layer_path(&relative).is_some() {
                layer_items.insert(relative, item.bytes.clone());
                continue;
            }
            if let Some(rest) = relative.strip_prefix("gfx/")
                && let Some((_file, leaf)) = rest.split_once('/')
                && let Some(stem) = leaf.strip_suffix(".png")
                && stem.parse::<u32>().is_ok()
            {
                continue;
            }
            if item.utf8
                && let Some(bytes) = &item.bytes
                && let Some(rest) = relative.strip_prefix(&format!("{QUESTS_DIR}/"))
                && !rest.contains('/')
                && let Some((stem, extension)) = rest.split_once('.')
                && let (Ok(key), Some(dialect)) =
                    (Key::new(stem), QuestDialect::from_extension(extension))
            {
                match String::from_utf8(bytes.clone()) {
                    Ok(text) => {
                        utf8_quests.push((relative, key, dialect, text));
                    }
                    Err(error) => {
                        report.error(
                            relative,
                            format!("recovered quest text is not valid UTF-8: {error}"),
                        );
                    }
                }
                continue;
            }
            overlay.insert(relative, item.bytes.clone());
        }
        let paths: Vec<String> = overlay.keys().cloned().collect();
        let overlay_fs = RecoveryFs {
            inner: fs,
            root,
            files: &overlay,
        };
        if !paths.is_empty() {
            let mut result =
                self.reload_changed_impl(&overlay_fs, root, &paths, false, false, false);
            report.changes.append(&mut result.changes);
            report.notes.append(&mut result.notes);
            report.errors.append(&mut result.errors);
            report.lock_repaired |= result.lock_repaired;
            report.reloaded_paths.append(&mut result.reloaded_paths);
        }
        for (relative, key, dialect, text) in utf8_quests {
            let source = QuestSource { dialect, text };
            let changed = self.quests.get(&key) != Some(&source);
            self.broken_files.remove(&relative);
            self.clear_quest_dirty(&key);
            if changed {
                self.quests.insert(key.clone(), source);
                self.touch();
                report.change(ReloadChange::Quest {
                    key,
                    removed: false,
                });
                report.reloaded_paths.push(relative);
            }
        }
        let failed: BTreeSet<String> = report
            .errors
            .iter()
            .map(|error| error.path.replace('\\', "/"))
            .collect();
        for item in items {
            let Some(relative) = normalize_relative(&item.path) else {
                continue;
            };
            if failed.contains(&relative) {
                continue;
            }
            if crate::gfx_layers::parse_layer_path(&relative).is_some() {
                continue;
            }
            if let Some(rest) = relative.strip_prefix("gfx/")
                && let Some((file, leaf)) = rest.split_once('/')
                && let Some(stem) = leaf.strip_suffix(".png")
                && let Ok(id) = stem.parse::<u32>()
            {
                if let Some(bytes) = &item.bytes {
                    self.gfx_insert_png(file, id, bytes.clone(), self.gfx_common_format(file));
                } else {
                    self.graphics
                        .files
                        .get_mut(file)
                        .and_then(|gfx| gfx.bitmaps.remove(&id));
                    self.dirty.gfx_pngs.remove(&(file.to_owned(), id));
                    self.dirty.deleted_gfx_pngs.insert((file.to_owned(), id));
                    self.touch();
                }
                continue;
            }
            self.mark_restored_dirty(&relative, item.bytes.is_some());
        }
        self.restore_layer_items(fs, root, &layer_items, &mut report);
        for item in items {
            let Some(relative) = normalize_relative(&item.path) else {
                continue;
            };
            // A failed item keeps its current disk baseline so Save still
            // reports the disk version as it was instead of as the snapshot's.
            if failed.contains(&relative) {
                continue;
            }
            self.set_disk_baseline_hash(&relative, item.base_hash.clone());
        }
        report
    }

    fn restore_layer_items(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        layer_items: &BTreeMap<String, Option<Vec<u8>>>,
        report: &mut ReloadReport,
    ) {
        let mut grouped: BTreeMap<
            crate::gfx_layers::GfxLayerKey,
            BTreeMap<String, Option<Vec<u8>>>,
        > = BTreeMap::new();
        for (path, bytes) in layer_items {
            let Some(parsed) = crate::gfx_layers::parse_layer_path(path) else {
                continue;
            };
            let key = match parsed {
                crate::gfx_layers::LayerPath::Toml(key) => key,
                crate::gfx_layers::LayerPath::Png { key, .. } => key,
            };
            grouped
                .entry(key)
                .or_default()
                .insert(path.clone(), bytes.clone());
        }
        for (key, files) in grouped {
            let toml_path = crate::gfx_layers::layer_toml_path(&key);
            let Some(toml_item) = files.get(&toml_path) else {
                continue;
            };
            let Some(toml_bytes) = toml_item else {
                self.gfx_layers.shift_remove(&key);
                for (path, bytes) in &files {
                    self.dirty.gfx_layer_files.remove(path);
                    if bytes.is_none() {
                        self.dirty.deleted_gfx_layer_files.insert(path.clone());
                    }
                }
                self.touch();
                continue;
            };
            let text = match String::from_utf8(toml_bytes.clone()) {
                Ok(text) => text,
                Err(error) => {
                    report.error(
                        toml_path,
                        format!("recovered layer file is not UTF-8: {error}"),
                    );
                    continue;
                }
            };
            let (rect, meta) = match crate::gfx_layers::parse_layers_toml(&key, &text) {
                Ok(parsed) => parsed,
                Err(error) => {
                    report.error(
                        toml_path,
                        format!("recovered layer file is invalid: {error}"),
                    );
                    continue;
                }
            };
            let mut layers = Vec::with_capacity(meta.len());
            let mut failed = false;
            for (index, (name, visible)) in meta.into_iter().enumerate() {
                let png_path = crate::gfx_layers::layer_png_path(&key, index);
                let Some(Some(bytes)) = files.get(&png_path) else {
                    report.error(png_path, "a recovered layer PNG is missing".to_owned());
                    failed = true;
                    break;
                };
                match eostudio_egf::png::decode_png(bytes) {
                    Ok(image) if image.width == rect.width && image.height == rect.height => {
                        layers.push(crate::gfx_layers::GfxLayer {
                            name,
                            visible,
                            image,
                        });
                    }
                    Ok(image) => {
                        report.error(
                            png_path,
                            format!(
                                "a recovered layer is {} \u{00d7} {}, expected {} \u{00d7} {}",
                                image.width, image.height, rect.width, rect.height
                            ),
                        );
                        failed = true;
                        break;
                    }
                    Err(error) => {
                        report.error(
                            png_path,
                            format!("a recovered layer PNG is invalid: {error}"),
                        );
                        failed = true;
                        break;
                    }
                }
            }
            if failed {
                continue;
            }
            let frame = crate::gfx_layers::GfxFrameLayers { rect, layers };
            let resource_bytes = match self.gfx_png_bytes(fs, root, &key.file, key.resource) {
                Ok(bytes) => bytes,
                Err(error) => {
                    report.error(toml_path, format!("the frame picture is missing: {error}"));
                    continue;
                }
            };
            let resource_image = match eostudio_egf::png::decode_png(&resource_bytes) {
                Ok(image) => image,
                Err(error) => {
                    report.error(
                        toml_path,
                        format!("the frame picture is unreadable: {error}"),
                    );
                    continue;
                }
            };
            let layout = crate::gfx_sheet::resource_layout(
                &key.file,
                key.entry_id,
                key.resource,
                resource_image.width,
                resource_image.height,
            );
            let matches = layout.frames.get(key.slice).is_some_and(|slice| {
                slice.rect == frame.rect
                    && crate::gfx_sheet::slice_image(&resource_image, slice.rect).is_some_and(
                        |pixels| {
                            crate::gfx_layers::flatten_layers(
                                &frame,
                                crate::gfx_paint::PaintKey::for_resource(
                                    &key.file,
                                    key.resource,
                                    Some(&resource_image),
                                ),
                            ) == pixels
                        },
                    )
            });
            if !matches {
                report.error(
                    toml_path.clone(),
                    "the recovered layers no longer match the frame picture".to_owned(),
                );
                continue;
            }
            self.gfx_layers.insert(key, frame);
            for (path, bytes) in &files {
                if bytes.is_some() {
                    self.dirty.deleted_gfx_layer_files.remove(path);
                    self.dirty.gfx_layer_files.insert(path.clone());
                } else {
                    self.dirty.gfx_layer_files.remove(path);
                    self.dirty.deleted_gfx_layer_files.insert(path.clone());
                }
            }
            self.touch();
        }
    }

    fn mark_restored_dirty(&mut self, relative: &str, present: bool) {
        match relative {
            MANIFEST_FILE => self.dirty.manifest = true,
            LOCK_FILE => self.dirty.lock = true,
            FORMULAS_FILE => self.dirty.formulas = true,
            CLIENT_TABLES_FILE => {
                self.dirty.client_tables = true;
                self.client_tables_missing = !present;
            }
            _ => {
                if let Some(rest) = relative.strip_prefix(&format!("{GUI_DIR}/")) {
                    if present {
                        self.dirty.deleted_gui_files.remove(rest);
                        self.dirty.gui_files.insert(rest.to_owned());
                    } else {
                        self.dirty.gui_files.remove(rest);
                        self.dirty.deleted_gui_files.insert(rest.to_owned());
                    }
                } else if let Some(rest) = relative.strip_prefix(&format!("{SCHEMA_DIR}/"))
                    && !rest.contains('/')
                    && let Some(table) = rest.strip_suffix(".toml")
                {
                    self.dirty.schemas.insert(table.to_owned());
                } else if let Some(rest) = relative.strip_prefix(&format!("{MAPS_DIR}/"))
                    && !rest.contains('/')
                    && let Some(stem) = rest.strip_suffix(".toml")
                    && let Ok(key) = Key::new(stem)
                {
                    if present {
                        self.dirty.deleted_maps.remove(&key);
                        self.dirty.maps.insert(key);
                    } else {
                        self.dirty.maps.remove(&key);
                        self.dirty.deleted_maps.insert(key);
                    }
                } else if let Some(rest) = relative.strip_prefix(&format!("{QUESTS_DIR}/"))
                    && !rest.contains('/')
                {
                    if let Some(stem) = rest.strip_suffix(".toml")
                        && let Ok(key) = Key::new(stem)
                    {
                        if present {
                            self.dirty.deleted_quest_meta.remove(relative);
                            self.dirty.quest_meta.insert(key);
                        } else {
                            self.dirty.quest_meta.remove(&key);
                            self.dirty.deleted_quest_meta.insert(relative.to_owned());
                        }
                    } else if let Some((stem, extension)) = rest.split_once('.')
                        && let (Ok(key), Some(_)) =
                            (Key::new(stem), QuestDialect::from_extension(extension))
                    {
                        if present {
                            self.dirty.deleted_quests.remove(relative);
                            self.dirty.quests.insert(key);
                        } else {
                            self.dirty.quests.remove(&key);
                            self.dirty.deleted_quests.insert(relative.to_owned());
                        }
                    }
                } else if let Some(rest) = relative.strip_prefix(&format!("{CLIENT_DIR}/")) {
                    if present {
                        self.dirty.deleted_client_files.remove(rest);
                        self.dirty.client_files.insert(rest.to_owned());
                    } else {
                        self.dirty.client_files.remove(rest);
                        self.dirty.deleted_client_files.insert(rest.to_owned());
                    }
                } else if let Some(rest) = relative.strip_prefix(&format!("{PASSTHROUGH_DIR}/")) {
                    if present {
                        self.dirty.deleted_passthrough.remove(rest);
                        self.dirty.passthrough.insert(rest.to_owned());
                    } else {
                        self.dirty.passthrough.remove(rest);
                        self.dirty.deleted_passthrough.insert(rest.to_owned());
                    }
                } else if let Some(rest) = relative.strip_prefix("gfx/")
                    && let Some((file, leaf)) = rest.split_once('/')
                {
                    if leaf == "_meta.toml" {
                        if present {
                            self.dirty.deleted_gfx_meta.remove(file);
                            self.dirty.gfx_meta.insert(file.to_owned());
                        } else {
                            self.dirty.gfx_meta.remove(file);
                            self.dirty.deleted_gfx_meta.insert(file.to_owned());
                        }
                    }
                } else if let Some((table, rest)) = relative.split_once('/')
                    && !rest.contains('/')
                    && let Some(stem) = rest.strip_suffix(".toml")
                    && let Ok(key) = Key::new(stem)
                {
                    let item = (table.to_owned(), key);
                    if present {
                        self.dirty.deleted_records.remove(&item);
                        self.dirty.records.insert(item);
                    } else {
                        self.dirty.records.remove(&item);
                        self.dirty.deleted_records.insert(item);
                    }
                }
            }
        }
        self.touch();
    }

    fn reload_one(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        relative: &str,
        report: &mut ReloadReport,
        gfx_meta_cache: &mut BTreeMap<
            String,
            Result<Option<super::graphics::GfxMetaFile>, ProjectError>,
        >,
    ) {
        let full = join(root, relative);
        match relative {
            MANIFEST_FILE => self.reload_manifest(fs, &full, report),
            LOCK_FILE => self.reload_lock(fs, &full, report),
            FORMULAS_FILE => self.reload_formulas(fs, &full, report),
            CLIENT_TABLES_FILE => self.reload_client_tables(fs, &full, report),
            _ if relative.starts_with(&format!("{GUI_DIR}/")) => {
                self.reload_gui_file(fs, root, relative, report);
            }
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
                    if let Some(stem) = rest.strip_suffix(".toml") {
                        if let Ok(key) = Key::new(stem) {
                            self.reload_quest_meta(fs, &full, relative, key, report);
                        }
                        return;
                    }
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
                if crate::gfx_layers::parse_layer_path(relative).is_some() {
                    self.reload_gfx_layers_file(fs, root, relative, report);
                    return;
                }
                if let Some(rest) = relative.strip_prefix("gfx/")
                    && let Some((file, leaf)) = rest.split_once('/')
                    && !leaf.contains('/')
                {
                    if leaf == "_meta.toml" {
                        match super::graphics::reload_gfx_meta(self, fs, root, file) {
                            Ok(true) => report.change(ReloadChange::GfxMeta {
                                file: file.to_owned(),
                            }),
                            Ok(false) => {}
                            Err(error) => report.error(relative, error.to_string()),
                        }
                    } else if let Some(stem) = leaf.strip_suffix(".png")
                        && let Ok(id) = stem.parse::<u32>()
                    {
                        let meta = gfx_meta_cache
                            .entry(file.to_owned())
                            .or_insert_with(|| super::graphics::load_gfx_meta_file(fs, root, file));
                        match meta {
                            Err(error) => report.error(relative, error.to_string()),
                            Ok(meta) => match super::graphics::reload_gfx_bitmap(
                                self,
                                fs,
                                root,
                                file,
                                id,
                                meta.as_ref(),
                            ) {
                                Ok((true, removed)) => {
                                    report.change(ReloadChange::GfxBitmap {
                                        file: file.to_owned(),
                                        id,
                                        removed,
                                    });
                                    self.revalidate_layers_after_bitmap(
                                        fs, root, file, id, removed, report,
                                    );
                                }
                                Ok((false, _)) => {}
                                Err(error) => report.error(relative, error.to_string()),
                            },
                        }
                    }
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

    fn revalidate_layers_after_bitmap(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        file: &str,
        id: u32,
        removed: bool,
        report: &mut ReloadReport,
    ) {
        let keys = self.gfx_layer_keys_for_resource(file, id);
        for key in keys {
            let problem = if removed {
                Some("the frame picture was removed".to_owned())
            } else {
                match super::graphics::read_frame_layers(fs, root, &self.graphics, &key) {
                    super::graphics::LoadedFrameLayers::Valid { .. } => None,
                    super::graphics::LoadedFrameLayers::Stale(reason) => Some(reason),
                    super::graphics::LoadedFrameLayers::Malformed(message) => Some(message),
                }
            };
            let Some(reason) = problem else {
                continue;
            };
            if self.drop_gfx_layers_for_key(&key, &reason) {
                report.change(ReloadChange::GfxLayers {
                    file: file.to_owned(),
                    entry_id: key.entry_id,
                    resource: key.resource,
                    slice: key.slice,
                    removed: true,
                });
            }
        }
    }

    fn reload_gfx_layers_file(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        relative: &str,
        report: &mut ReloadReport,
    ) {
        let Some(parsed) = crate::gfx_layers::parse_layer_path(relative) else {
            return;
        };
        let key = match parsed {
            crate::gfx_layers::LayerPath::Toml(key) => key,
            crate::gfx_layers::LayerPath::Png { key, .. } => key,
        };
        let toml_relative = crate::gfx_layers::layer_toml_path(&key);
        let toml_full = join(root, &toml_relative);
        if !fs.exists(&toml_full).unwrap_or(false) {
            let existed = self.gfx_layers.shift_remove(&key).is_some();
            let prefix = format!(
                "gfx/{}/layers/{}/{}-{}-",
                key.file, key.entry_id, key.resource, key.slice
            );
            self.dirty
                .gfx_layer_files
                .retain(|path| path != &toml_relative && !path.starts_with(&prefix));
            self.dirty
                .deleted_gfx_layer_files
                .retain(|path| path != &toml_relative && !path.starts_with(&prefix));
            if existed {
                self.touch();
                report.change(ReloadChange::GfxLayers {
                    file: key.file.clone(),
                    entry_id: key.entry_id,
                    resource: key.resource,
                    slice: key.slice,
                    removed: true,
                });
            }
            return;
        }
        match super::graphics::read_frame_layers(fs, root, &self.graphics, &key) {
            super::graphics::LoadedFrameLayers::Valid { frame, .. } => {
                let changed = self.gfx_layers.get(&key) != Some(&frame);
                let paths = crate::gfx_layers::layer_stack_paths(&key, frame.layers.len());
                if changed {
                    self.gfx_layers.insert(key.clone(), frame);
                    self.touch();
                    report.change(ReloadChange::GfxLayers {
                        file: key.file.clone(),
                        entry_id: key.entry_id,
                        resource: key.resource,
                        slice: key.slice,
                        removed: false,
                    });
                }
                for path in paths {
                    self.dirty.gfx_layer_files.remove(&path);
                    self.dirty.deleted_gfx_layer_files.remove(&path);
                }
            }
            super::graphics::LoadedFrameLayers::Stale(reason) => {
                let existed = self.drop_gfx_layers_for_key(&key, &reason);
                if existed {
                    report.change(ReloadChange::GfxLayers {
                        file: key.file.clone(),
                        entry_id: key.entry_id,
                        resource: key.resource,
                        slice: key.slice,
                        removed: true,
                    });
                }
            }
            super::graphics::LoadedFrameLayers::Malformed(message) => {
                report.error(relative, message);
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

    fn reload_gui_file(
        &mut self,
        fs: &dyn super::Fs,
        root: &str,
        relative: &str,
        report: &mut ReloadReport,
    ) {
        let Some(rest) = relative.strip_prefix(&format!("{GUI_DIR}/")) else {
            return;
        };
        let full = join(root, relative);
        if !fs.exists(&full).unwrap_or(false) {
            self.broken_files.remove(relative);
            self.dirty.gui_files.remove(rest);
            if self.gui.clear_file(rest) {
                self.gui_generation = self.gui_generation.wrapping_add(1);
                self.touch();
                report.change(ReloadChange::GuiFile {
                    relative: rest.to_owned(),
                    removed: true,
                });
            }
            self.dirty.deleted_gui_files.remove(rest);
            return;
        }
        let text = match read_utf8(fs, &full) {
            Ok(text) => text,
            Err(error) => {
                report.error(relative, error);
                return;
            }
        };
        let before = self.gui.file_toml(rest);
        match self.gui.set_file_text(rest, &text) {
            Ok(()) => {
                self.broken_files.remove(relative);
                self.dirty.gui_files.remove(rest);
                self.dirty.deleted_gui_files.remove(rest);
                let after = self.gui.file_toml(rest);
                if after != before {
                    self.gui_generation = self.gui_generation.wrapping_add(1);
                    self.touch();
                    report.change(ReloadChange::GuiFile {
                        relative: rest.to_owned(),
                        removed: false,
                    });
                }
            }
            Err(error) => {
                report.error(relative, error.to_string());
            }
        }
    }

    fn reload_client_tables(&mut self, fs: &dyn super::Fs, path: &str, report: &mut ReloadReport) {
        if !fs.exists(path).unwrap_or(false) {
            let defaults = ClientTables::for_preset(&self.manifest.preset)
                .unwrap_or_else(|_| ClientTables::defaults_03x());
            self.client_tables_missing = true;
            self.broken_files.remove(CLIENT_TABLES_FILE);
            if self.client_tables != defaults {
                self.client_tables = defaults;
                self.client_tables_generation = self.client_tables_generation.wrapping_add(1);
                self.touch();
                report.change(ReloadChange::ClientTables);
            }
            self.dirty.client_tables = false;
            return;
        }
        match read_utf8(fs, path)
            .and_then(|text| ClientTables::from_toml(&text).map_err(|error| error.to_string()))
        {
            Ok(tables) => {
                self.client_tables_missing = false;
                self.broken_files.remove(CLIENT_TABLES_FILE);
                if tables != self.client_tables {
                    self.client_tables = tables;
                    self.client_tables_generation = self.client_tables_generation.wrapping_add(1);
                    self.touch();
                    report.change(ReloadChange::ClientTables);
                }
                self.dirty.client_tables = false;
            }
            Err(error) => report.error(CLIENT_TABLES_FILE, error),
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
        let manifest_changed = if let Some(before) = self.schemas.get(table).cloned() {
            crate::schema_edit::manifest_sync::migrate_manifest_for_schema(
                self, table, &before, &schema, true,
            )
        } else {
            false
        };
        if manifest_changed {
            self.mark_manifest_dirty();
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
            let broken_had = self.broken_files.remove(&relative).is_some();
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
            if existed || attached_removed || dirty_had || broken_had {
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
                let existed = self
                    .tables
                    .get_mut(table)
                    .and_then(|records| records.shift_remove(&key))
                    .is_some();
                self.clear_record_dirty(table, &key);
                self.note_broken_file(&relative, None, &error);
                if existed {
                    report.change(ReloadChange::Record {
                        table: table.to_owned(),
                        key,
                        removed: true,
                    });
                }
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
                    self.broken_files.remove(&relative);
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
                Err(error) => {
                    let existed = self
                        .tables
                        .get_mut(table)
                        .and_then(|records| records.shift_remove(&key))
                        .is_some();
                    self.clear_record_dirty(table, &key);
                    self.note_broken_file(&relative, Some(&text), &error.to_string());
                    if existed {
                        report.change(ReloadChange::Record {
                            table: table.to_owned(),
                            key,
                            removed: true,
                        });
                    }
                    report.error(&relative, error.to_string());
                }
            }
            return;
        }
        let attached_refs: Vec<&Schema> = attached_schemas.iter().collect();
        let parsed = record_from_toml_with_owner_and_warnings(&schema, &key, &text, &attached_refs);
        let (record, attached) = match parsed {
            Ok((record, attached, _warnings)) => (record, attached),
            Err(error) => {
                let existed = self
                    .tables
                    .get_mut(table)
                    .and_then(|records| records.shift_remove(&key))
                    .is_some();
                for attached_schema in &attached_schemas {
                    if let Some(owners) = self.attached.get_mut(&attached_schema.table) {
                        owners.shift_remove(&key);
                    }
                }
                self.clear_record_dirty(table, &key);
                self.note_broken_file(&relative, Some(&text), &error.to_string());
                if existed {
                    report.change(ReloadChange::Record {
                        table: table.to_owned(),
                        key: key.clone(),
                        removed: true,
                    });
                }
                report.error(&relative, error.to_string());
                return;
            }
        };
        self.broken_files.remove(&relative);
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
            let broken_had = self.broken_files.remove(&relative).is_some();
            let existed = self.map_documents.shift_remove(&key).is_some();
            let dirty_had =
                self.dirty.maps.contains(&key) || self.dirty.deleted_maps.contains(&key);
            self.clear_map_dirty(&key);
            if existed || dirty_had || broken_had {
                self.touch();
                self.touch_walkability();
                report.change(ReloadChange::Map { key, removed: true });
            }
            return;
        }
        let text = match read_utf8(fs, &path) {
            Ok(text) => text,
            Err(error) => {
                let existed = self.map_documents.shift_remove(&key).is_some();
                self.clear_map_dirty(&key);
                self.note_broken_file(&relative, None, &error);
                if existed {
                    self.touch_walkability();
                    report.change(ReloadChange::Map {
                        key: key.clone(),
                        removed: true,
                    });
                }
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
                self.broken_files.remove(&relative);
                self.clear_map_dirty(&key);
                if changed {
                    self.map_documents.insert(key.clone(), map);
                    self.touch();
                    self.touch_walkability();
                    report.change(ReloadChange::Map {
                        key,
                        removed: false,
                    });
                }
            }
            Err(error) => {
                let existed = self.map_documents.shift_remove(&key).is_some();
                self.clear_map_dirty(&key);
                self.note_broken_file(&relative, Some(&text), &error.to_string());
                if existed {
                    self.touch_walkability();
                    report.change(ReloadChange::Map {
                        key: key.clone(),
                        removed: true,
                    });
                }
                report.error(&relative, error.to_string());
            }
        }
    }

    fn reload_quest_meta(
        &mut self,
        fs: &dyn super::Fs,
        path: &str,
        relative: &str,
        key: Key,
        report: &mut ReloadReport,
    ) {
        let dirty_had = self.dirty.quest_meta.contains(&key)
            || self.dirty.deleted_quest_meta.contains(relative);
        if !fs.exists(path).unwrap_or(false) {
            self.broken_files.remove(relative);
            let existed = self.quest_meta.shift_remove(&key).is_some();
            self.dirty.quest_meta.remove(&key);
            self.dirty.deleted_quest_meta.remove(relative);
            if existed || dirty_had {
                self.touch();
                report.change(ReloadChange::QuestMeta { key, removed: true });
            }
            return;
        }
        let text = match read_utf8(fs, path) {
            Ok(text) => text,
            Err(error) => {
                let existed = self.quest_meta.shift_remove(&key).is_some();
                if existed {
                    report.change(ReloadChange::QuestMeta {
                        key: key.clone(),
                        removed: true,
                    });
                }
                self.note_broken_file(relative, None, &error);
                report.error(relative, error);
                return;
            }
        };
        let meta = match super::QuestMeta::from_toml(&key, &text) {
            Ok(meta) => meta,
            Err(error) => {
                let existed = self.quest_meta.shift_remove(&key).is_some();
                if existed {
                    report.change(ReloadChange::QuestMeta {
                        key: key.clone(),
                        removed: true,
                    });
                }
                self.note_broken_file(relative, Some(&text), &error);
                report.error(relative, error);
                return;
            }
        };
        self.broken_files.remove(relative);
        let next = if meta.is_empty() { None } else { Some(meta) };
        let previous = self.quest_meta.get(&key).cloned();
        let changed = previous != next;
        self.dirty.quest_meta.remove(&key);
        self.dirty.deleted_quest_meta.remove(relative);
        match next {
            Some(meta) => {
                self.quest_meta.insert(key.clone(), meta);
            }
            None => {
                self.quest_meta.shift_remove(&key);
            }
        }
        if changed || dirty_had {
            self.touch();
            report.change(ReloadChange::QuestMeta {
                key: key.clone(),
                removed: !self.quest_meta.contains_key(&key),
            });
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
        self.broken_files.remove(relative);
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
                self.broken_files
                    .remove(&format!("{CLIENT_DIR}/{relative}"));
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
                self.broken_files
                    .remove(&format!("{PASSTHROUGH_DIR}/{relative}"));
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
    use crate::project::{DirEntry, Fs, FsError, MemoryFs, Project, blank_record};
    use crate::record::Value;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn key(name: &str) -> Key {
        Key::new(name).expect("valid key")
    }

    fn path(name: &str) -> String {
        format!("proj/{name}")
    }

    struct ChangingFs<'a> {
        inner: &'a MemoryFs,
        target: String,
        first: Vec<u8>,
        second: Vec<u8>,
        reads: AtomicUsize,
    }

    impl Fs for ChangingFs<'_> {
        fn read(&self, path: &str) -> Result<Vec<u8>, FsError> {
            if path == self.target {
                let index = self.reads.fetch_add(1, Ordering::Relaxed);
                return Ok(if index < 2 {
                    self.first.clone()
                } else {
                    self.second.clone()
                });
            }
            self.inner.read(path)
        }

        fn write(&self, path: &str, bytes: &[u8]) -> Result<(), FsError> {
            self.inner.write(path, bytes)
        }

        fn create_dir_all(&self, path: &str) -> Result<(), FsError> {
            self.inner.create_dir_all(path)
        }

        fn list_dir(&self, path: &str) -> Result<Vec<DirEntry>, FsError> {
            self.inner.list_dir(path)
        }

        fn exists(&self, path: &str) -> Result<bool, FsError> {
            self.inner.exists(path)
        }

        fn remove_file(&self, path: &str) -> Result<(), FsError> {
            self.inner.remove_file(path)
        }
    }

    /// Plain reference: every path the model can know, regardless of any
    /// bucket optimisation in `known_paths_under`.
    fn all_known_paths(project: &Project) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        for path in [
            super::super::MANIFEST_FILE,
            super::super::LOCK_FILE,
            crate::formulas::FORMULAS_FILE,
            crate::client_tables::CLIENT_TABLES_FILE,
        ] {
            out.insert(path.to_owned());
        }
        for (table, records) in &project.tables {
            for key in records.keys() {
                out.insert(format!("{table}/{key}.toml"));
            }
        }
        for key in project.map_documents.keys() {
            out.insert(format!("maps/{key}.toml"));
        }
        for (key, source) in &project.quests {
            out.insert(format!("quests/{key}.{}", source.dialect.extension()));
        }
        for key in project.quest_meta.keys() {
            out.insert(format!("quests/{key}.toml"));
        }
        for table in project.schemas.keys().chain(project.schema_files.keys()) {
            out.insert(format!("schema/{table}.toml"));
        }
        for relative in project.client_files.keys() {
            out.insert(format!("client/{relative}"));
        }
        for relative in project.passthrough.keys() {
            out.insert(format!("passthrough/{relative}"));
        }
        for (file, gfx) in &project.graphics.files {
            out.insert(format!("gfx/{file}/_meta.toml"));
            for id in gfx.bitmaps.keys() {
                out.insert(format!("gfx/{file}/{id}.png"));
            }
        }
        for (key, frame) in &project.gfx_layers {
            out.extend(crate::gfx_layers::layer_stack_paths(
                key,
                frame.layers.len(),
            ));
        }
        out.extend(project.broken_files.keys().cloned());
        out
    }

    #[test]
    fn known_paths_under_matches_all_model_paths_for_every_folder() {
        use crate::gfx_layers::{GfxFrameLayers, GfxLayer, GfxLayerKey};
        use crate::gfx_sheet::SheetRect;
        use crate::map_model::MapDocument;
        use crate::project::{BrokenFile, QuestMeta};
        use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};

        let mut project = Project::from_preset("0.3.x", "Everything").unwrap();
        let schema = project.schema("items").unwrap().clone();
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str("Sword".into()));
        project.insert_record("items", key("sword"), record);
        if let Some(map_schema) = project.schema("maps").cloned() {
            project.insert_map_document(key("test_map"), MapDocument::empty(&map_schema));
        }
        project.insert_quest(
            key("intro"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project.set_quest_meta(
            key("intro"),
            Some(QuestMeta {
                title: "Intro".to_owned(),
            }),
        );
        project.insert_client_file("help/index.txt".to_owned(), b"hello\n".to_vec());
        project.insert_passthrough("server/plugins.txt".to_owned(), b"plugin".to_vec());
        project.insert_passthrough("client/extra.bin".to_owned(), vec![1, 2, 3]);

        let format = BitmapFormat::default_new();
        let image = Rgba8Image::new(2, 2, [255, 0, 0, 255].repeat(4)).unwrap();
        project
            .gfx_insert_image("gfx003", 7, &image, format.clone())
            .unwrap();
        project
            .gfx_insert_image("gfx010", 1, &image, format)
            .unwrap();
        let layer_key = GfxLayerKey::new("gfx003", 7, 7, 0);
        let frame = GfxFrameLayers {
            rect: SheetRect::new(0, 0, 2, 2),
            layers: vec![
                GfxLayer {
                    name: "Background".to_owned(),
                    visible: true,
                    image: image.clone(),
                },
                GfxLayer {
                    name: "Top".to_owned(),
                    visible: true,
                    image,
                },
            ],
        };
        project.set_gfx_frame_layers(layer_key, Some(frame));

        for path in [
            "maps/bad_map.toml",
            "quests/bad_quest.oqf",
            "schema/bad_schema.toml",
            "gfx/bad_gfx/_meta.toml",
            "gfx/gfx003/layers/7/bad.toml",
            "x/mystery.toml",
            "client/broken.txt",
            "passthrough/server/broken.txt",
            "items/bad.toml",
        ] {
            project.broken_files.insert(
                path.to_owned(),
                BrokenFile {
                    path: path.to_owned(),
                    message: "bad file".to_owned(),
                    line: Some(1),
                    merge_conflict: false,
                },
            );
        }

        let expected = all_known_paths(&project);
        let mut prefixes: BTreeSet<String> = BTreeSet::new();
        for path in &expected {
            let mut end = 0;
            while let Some(offset) = path[end..].find('/') {
                let cut = end + offset + 1;
                prefixes.insert(path[..cut].to_owned());
                end = cut;
            }
        }
        for prefix in [
            "gfx/",
            "gfx/gfx003/",
            "gfx/gfx003/layers/",
            "gfx/gfx003/7.png/",
            "maps/",
            "quests/",
            "schema/",
            "client/",
            "passthrough/",
            "items/",
            "x/",
        ] {
            prefixes.insert(prefix.to_owned());
        }
        for prefix in prefixes {
            let want: BTreeSet<String> = expected
                .iter()
                .filter(|path| path.starts_with(&prefix))
                .cloned()
                .collect();
            let got = project.known_paths_under(&prefix);
            assert_eq!(got, want, "prefix {prefix:?}");
        }
    }

    #[test]
    fn reload_records_seen_content_before_reading_the_new_content() {
        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Reload Race").unwrap();
        let schema = project.schema("items").unwrap().clone();
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str("Sword".to_owned()));
        project.insert_record("items", key("sword"), record);
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();

        let relative = "items/sword.toml";
        let target = path(relative);
        let original = String::from_utf8(fs.read(&target).unwrap()).unwrap();
        let first = original.replace("Sword", "First");
        let second = original.replace("Sword", "Second");
        assert_ne!(original, first);
        // The own-save filter and the seen-content snapshot read the first
        // bytes; the actual reload then reads bytes changed in between.
        let changing = ChangingFs {
            inner: &fs,
            target,
            first: first.into_bytes(),
            second: second.into_bytes(),
            reads: AtomicUsize::new(0),
        };

        let report = project.reload_changed(&changing, "proj", &[relative.to_owned()]);
        assert_eq!(report.errors, Vec::new());
        assert_eq!(
            project.tables["items"][&key("sword")].get("name"),
            Some(&Value::Str("Second".to_owned())),
            "reload reads the bytes that changed after the seen-content read"
        );
        assert!(
            !project.matches_seen_content(&changing, "proj", relative),
            "content changing between the seen read and reload stays reportable"
        );
    }

    #[test]
    fn external_record_edit_add_delete_and_own_save_ignored() {
        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Reload Test").unwrap();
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
        let mut project = Project::from_preset("0.3.x", "Reload Other").unwrap();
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
        let mut project = Project::from_preset("0.3.x", "Lock Repair").unwrap();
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
        let mut project = Project::from_preset("0.3.x", "Lock Reload").unwrap();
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

    #[test]
    fn external_gfx_png_meta_and_quest_meta_reload_and_clear_baselines() {
        use crate::project::QuestMeta;
        use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};
        use eostudio_egf::png::encode_png;

        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Gfx Reload").unwrap();
        let quest_key = key("intro");
        project.insert_quest(
            quest_key.clone(),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project.set_quest_meta(
            quest_key.clone(),
            Some(QuestMeta {
                title: "Old Title".to_owned(),
            }),
        );
        let first = Rgba8Image::new(2, 2, [255, 0, 0, 255].repeat(4)).unwrap();
        let second = Rgba8Image::new(2, 2, [0, 255, 0, 255].repeat(4)).unwrap();
        let first_png = encode_png(&first).unwrap();
        let second_png = encode_png(&second).unwrap();
        let format = BitmapFormat::default_new();
        project.gfx_insert_png("gfx003", 7, first_png.clone(), format.clone());
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();

        // External PNG bytes change: reload reports it, clears dirty, and
        // updates the clean baseline so a later save is not a conflict.
        fs.write(&path("gfx/gfx003/7.png"), &second_png).unwrap();
        let report = project.reload_changed(&fs, "proj", &["gfx/gfx003/7.png".to_owned()]);
        assert_eq!(report.errors, Vec::new());
        assert_eq!(
            report.changes,
            vec![ReloadChange::GfxBitmap {
                file: "gfx003".to_owned(),
                id: 7,
                removed: false,
            }]
        );
        assert_eq!(report.reloaded_paths, vec!["gfx/gfx003/7.png".to_owned()]);
        assert_eq!(
            project.gfx_png_bytes(&fs, "proj", "gfx003", 7).unwrap(),
            second_png
        );
        assert!(project.save_conflicts(&fs, "proj").is_empty());

        // External _meta.toml change reloads metadata and is reported.
        let meta_path = path("gfx/gfx003/_meta.toml");
        let mut meta_text = String::from_utf8(fs.read(&meta_path).unwrap()).unwrap();
        meta_text.push_str("\n# external\n");
        fs.write(&meta_path, meta_text.as_bytes()).unwrap();
        let report = project.reload_changed(&fs, "proj", &["gfx/gfx003/_meta.toml".to_owned()]);
        assert_eq!(
            report.changes,
            vec![ReloadChange::GfxMeta {
                file: "gfx003".to_owned()
            }]
        );

        // External quest metadata .toml reloads the title instead of being skipped.
        let quest_meta_text = fs.read(&path("quests/intro.toml")).unwrap();
        let edited = String::from_utf8(quest_meta_text)
            .unwrap()
            .replace("Old Title", "New Title");
        fs.write(&path("quests/intro.toml"), edited.as_bytes())
            .unwrap();
        let report = project.reload_changed(&fs, "proj", &["quests/intro.toml".to_owned()]);
        assert_eq!(
            report.changes,
            vec![ReloadChange::QuestMeta {
                key: quest_key.clone(),
                removed: false
            }]
        );
        assert_eq!(project.quest_meta[&quest_key].title, "New Title");
        assert!(!project.is_dirty());
        assert!(project.save_conflicts(&fs, "proj").is_empty());
    }

    #[test]
    fn external_record_reload_refreshes_clean_baseline_and_detects_save_conflict() {
        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Conflicts").unwrap();
        let schema = project.schema("items").unwrap().clone();
        let sword = key("sword");
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str("Sword".to_owned()));
        project.insert_record("items", sword.clone(), record);
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();

        // Dirty studio edit with the same disk content is not a conflict.
        project
            .record_mut("items", &sword)
            .unwrap()
            .insert("name".into(), Value::Str("Mine".to_owned()));
        assert!(project.save_conflicts(&fs, "proj").is_empty());

        // A newer disk version conflicts with the unsaved edit.
        let disk_text = String::from_utf8(fs.read(&path("items/sword.toml")).unwrap())
            .unwrap()
            .replace("Sword", "Disk");
        fs.write(&path("items/sword.toml"), disk_text.as_bytes())
            .unwrap();
        assert_eq!(
            project.save_conflicts(&fs, "proj"),
            vec!["items/sword.toml".to_owned()]
        );

        // Reloading the disk version clears the conflict baseline.
        let report = project.reload_changed_forced(&fs, "proj", &["items/sword.toml".to_owned()]);
        assert_eq!(report.changes.len(), 1);
        assert_eq!(
            project.tables["items"][&sword].get("name"),
            Some(&Value::Str("Disk".to_owned()))
        );
        assert!(project.save_conflicts(&fs, "proj").is_empty());
    }

    #[test]
    fn gfx_frame_layers_reload_save_and_drop_when_stale() {
        use crate::gfx_layers::{self, GfxFrameLayers, GfxLayer, GfxLayerKey};
        use crate::gfx_paint::PaintKey;
        use crate::gfx_sheet::SheetRect;
        use eostudio_egf::bitmap::{BitmapFormat, Rgba8Image};
        use eostudio_egf::png::encode_png;

        let fs = MemoryFs::new();
        let mut project = Project::from_preset("0.3.x", "Layers").unwrap();
        let format = BitmapFormat::default_new();
        let key = GfxLayerKey::new("gfx003", 7, 7, 0);
        let rect = SheetRect::new(0, 0, 2, 2);
        let bottom = Rgba8Image::new(
            2,
            2,
            vec![255, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255],
        )
        .unwrap();
        let top = Rgba8Image::new(
            2,
            2,
            vec![0, 0, 0, 255, 0, 255, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255],
        )
        .unwrap();
        let frame = GfxFrameLayers {
            rect,
            layers: vec![
                GfxLayer {
                    name: "Background".to_owned(),
                    visible: true,
                    image: bottom,
                },
                GfxLayer {
                    name: "Top".to_owned(),
                    visible: true,
                    image: top,
                },
            ],
        };
        let flat = gfx_layers::flatten_layers(&frame, PaintKey::Black);
        project
            .gfx_insert_image("gfx003", 7, &flat, format.clone())
            .unwrap();
        project.set_gfx_frame_layers(key.clone(), Some(frame.clone()));
        project.save(&fs, "proj").unwrap();
        let mut project = Project::load(&fs, "proj").unwrap();
        assert_eq!(project.gfx_frame_layers(&key), Some(&frame));
        assert!(!project.is_dirty());

        // External layer-file edit reloads the layer stack without dirtying.
        let mut renamed = frame.clone();
        renamed.layers[1].name = "Shading".to_owned();
        let toml_path = path(&gfx_layers::layer_toml_path(&key));
        fs.write(
            &toml_path,
            gfx_layers::layers_toml(&key, &renamed).as_bytes(),
        )
        .unwrap();
        let report = project.reload_changed(&fs, "proj", &[gfx_layers::layer_toml_path(&key)]);
        assert_eq!(report.errors, Vec::new());
        assert!(
            report
                .changes
                .iter()
                .any(|change| matches!(change, ReloadChange::GfxLayers { removed: false, .. }))
        );
        assert_eq!(
            project
                .gfx_frame_layers(&key)
                .map(|saved| saved.layers[1].name.as_str()),
            Some("Shading")
        );
        assert!(!project.is_dirty());

        // External replacement of the flattened picture makes the layer files
        // stale: the flattened picture wins and the files are deleted on save.
        let replacement = Rgba8Image::new(2, 2, [10, 20, 30, 255].repeat(4)).unwrap();
        fs.write(
            &path("gfx/gfx003/7.png"),
            &encode_png(&replacement).unwrap(),
        )
        .unwrap();
        let report = project.reload_changed(&fs, "proj", &["gfx/gfx003/7.png".to_owned()]);
        assert_eq!(report.errors, Vec::new());
        assert!(
            report
                .changes
                .iter()
                .any(|change| matches!(change, ReloadChange::GfxLayers { removed: true, .. }))
        );
        assert!(
            report.notes.iter().all(|note| !note.contains("stale")),
            "stale-layer notices are formatted with display names in the app: {:?}",
            report.notes
        );
        let notices = project.take_gfx_layer_notices();
        assert!(
            notices.contains(&("gfx003".to_owned(), 7)),
            "dropped layer group recorded for app notice: {notices:?}"
        );
        assert!(project.gfx_frame_layers(&key).is_none());
        assert!(project.is_dirty());
        project.save(&fs, "proj").unwrap();
        assert!(!fs.exists(&toml_path).unwrap());
        assert!(
            !fs.exists(&path(&gfx_layers::layer_png_path(&key, 1)))
                .unwrap()
        );
        let clean = Project::load(&fs, "proj").unwrap();
        assert!(!clean.is_dirty());
        assert_eq!(
            clean.gfx_load_image(&fs, "proj", "gfx003", 7).unwrap(),
            replacement
        );
    }
}
