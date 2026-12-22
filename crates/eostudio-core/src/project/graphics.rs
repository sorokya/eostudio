//! Lazily loaded graphics store for a project (M2.4, DESIGN.md §4.1).
//!
//! A gfx file (`gfx0901`) maps resource ids to PNG files under
//! `gfx/<file>/<id>.png`. Project load reads only the directory listing and
//! `_meta.toml` (the file's most common [`BitmapFormat`] plus per-id
//! overrides); PNG bytes are read and decoded on demand through [`Fs`].
//!
//! Only format data is stored. DIB junk side bytes (non-zero row padding, the
//! unused 16-bpp high bit and trailing bytes) are dropped on import, per the
//! M2.1 decision in `docs/milestones/M2.md`.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_egf::bitmap::{BitmapError, BitmapFormat, Rgba8Image};
use eostudio_egf::png::{decode_png, encode_png};
use indexmap::IndexMap;
use serde::Deserialize;

use super::fs::{Fs, is_temp_file_name};
use super::{GFX_DIR, Project, ProjectError, hash_bytes, join};

/// One bitmap in a gfx file: its DIB format and, if added/replaced in memory,
/// the pending encoded PNG bytes waiting to be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GfxBitmap {
    pub format: BitmapFormat,
    pub(crate) pending_png: Option<Vec<u8>>,
}

/// One gfx file in the project, keyed by its file stem (`gfx001`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GfxFile {
    pub bitmaps: BTreeMap<u32, GfxBitmap>,
}

/// All graphics files in the project. Only metadata is loaded at project load.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphicsStore {
    pub files: IndexMap<String, GfxFile>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct GfxMetaRead {
    default: BitmapFormat,
    #[serde(default)]
    overrides: BTreeMap<String, toml::Table>,
}

/// The most common format in `bitmaps`; ties pick the lexicographically
/// smallest format so the result is deterministic (`BitmapFormat: Ord`).
fn most_common_format(bitmaps: &BTreeMap<u32, GfxBitmap>) -> BitmapFormat {
    let mut counts: BTreeMap<BitmapFormat, usize> = BTreeMap::new();
    for bitmap in bitmaps.values() {
        *counts.entry(bitmap.format.clone()).or_default() += 1;
    }
    let mut best: Option<(BitmapFormat, usize)> = None;
    for (format, count) in counts {
        if best
            .as_ref()
            .is_none_or(|(_, best_count)| count > *best_count)
        {
            best = Some((format, count));
        }
    }
    best.map(|(format, _)| format)
        .unwrap_or_else(BitmapFormat::default_new)
}

/// Builds the minimal override table: only fields whose serialized value
/// differs from `default`, plus explicit clear markers (`masks = false`,
/// empty arrays) for optional fields present in the default but absent here.
fn override_table(
    default: &BitmapFormat,
    format: &BitmapFormat,
) -> Result<toml::Table, toml::ser::Error> {
    let default_table = toml::Table::try_from(default)?;
    let format_table = toml::Table::try_from(format)?;
    let mut out = toml::Table::new();
    for (key, value) in &format_table {
        if default_table.get(key) != Some(value) {
            out.insert(key.clone(), value.clone());
        }
    }
    for key in default_table.keys() {
        if format_table.contains_key(key) {
            continue;
        }
        if key == "masks" {
            out.insert(key.clone(), toml::Value::Boolean(false));
        }
    }
    Ok(out)
}

fn toml_string(text: &str) -> String {
    let mut out = String::from("\"");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                out.push_str(&format!("\\u{:04X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn toml_inline(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => toml_string(text),
        toml::Value::Integer(value) => value.to_string(),
        toml::Value::Float(value) => value.to_string(),
        toml::Value::Boolean(value) => value.to_string(),
        toml::Value::Datetime(value) => value.to_string(),
        toml::Value::Array(items) => {
            let joined = items.iter().map(toml_inline).collect::<Vec<_>>().join(", ");
            format!("[{joined}]")
        }
        toml::Value::Table(table) => {
            let joined = table
                .iter()
                .map(|(key, value)| format!("{key} = {}", toml_inline(value)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{ {joined} }}")
        }
    }
}

fn write_toml_section(out: &mut String, header: &str, table: &toml::Table) {
    out.push('[');
    out.push_str(header);
    out.push_str("]\n");
    for (key, value) in table {
        out.push_str(key);
        out.push_str(" = ");
        out.push_str(&toml_inline(value));
        out.push('\n');
    }
}

pub(crate) fn gfx_meta_toml(gfx: &GfxFile) -> Result<Option<String>, toml::ser::Error> {
    if gfx.bitmaps.is_empty() {
        return Ok(None);
    }
    let default = most_common_format(&gfx.bitmaps);
    let default_table = toml::Table::try_from(&default)?;
    let mut out = String::new();
    write_toml_section(&mut out, "default", &default_table);
    for (id, bitmap) in &gfx.bitmaps {
        if bitmap.format == default {
            continue;
        }
        let patch = override_table(&default, &bitmap.format)?;
        out.push('\n');
        write_toml_section(&mut out, &format!("overrides.{id}"), &patch);
    }
    Ok(Some(out))
}

fn parse_gfx_meta(
    path: &str,
    bytes: &[u8],
) -> Result<(BitmapFormat, BTreeMap<u32, BitmapFormat>), ProjectError> {
    let text = crate::project::utf8(path, bytes)?;
    let raw: GfxMetaRead = toml::from_str(&text).map_err(|error| ProjectError::Parse {
        path: path.to_owned(),
        message: format!("invalid _meta.toml: {error}"),
    })?;
    let default_table =
        toml::Table::try_from(&raw.default).map_err(|error| ProjectError::Parse {
            path: path.to_owned(),
            message: format!("invalid default format: {error}"),
        })?;
    let mut overrides = BTreeMap::new();
    for (key, patch) in raw.overrides {
        let id = key.parse::<u32>().map_err(|_| ProjectError::Parse {
            path: path.to_owned(),
            message: format!("invalid bitmap id `{key}` in _meta.toml"),
        })?;
        let mut merged = default_table.clone();
        for (field, value) in patch {
            let clear_masks = field == "masks"
                && match &value {
                    toml::Value::Boolean(false) => true,
                    toml::Value::String(name) => name == "none",
                    _ => false,
                };
            if clear_masks {
                merged.remove("masks");
            } else {
                merged.insert(field, value);
            }
        }
        let format: BitmapFormat = merged.try_into().map_err(|error| ProjectError::Parse {
            path: path.to_owned(),
            message: format!("invalid override for bitmap {id}: {error}"),
        })?;
        overrides.insert(id, format);
    }
    Ok((raw.default, overrides))
}

/// Loads all gfx metadata under `<root>/gfx` without reading any PNG file.
/// Returns the store plus the raw `_meta.toml` bytes keyed by graphics file,
/// used as the save-conflict baseline for graphics metadata.
pub(crate) type LoadedGraphics = (
    GraphicsStore,
    std::collections::BTreeMap<String, Vec<u8>>,
    Vec<(String, String)>,
    usize,
);

pub(crate) fn load_graphics(fs: &dyn Fs, root: &str) -> Result<LoadedGraphics, ProjectError> {
    let gfx_dir = join(root, GFX_DIR);
    let mut store = GraphicsStore::default();
    let mut meta_files = std::collections::BTreeMap::new();
    let mut broken: Vec<(String, String)> = Vec::new();
    let mut temp_removed = 0usize;
    if !fs.exists(&gfx_dir)? {
        return Ok((store, meta_files, broken, temp_removed));
    }
    let mut entries = fs.list_dir(&gfx_dir)?;
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    for entry in entries {
        if !entry.is_dir {
            if is_temp_file_name(&entry.name)
                && fs
                    .remove_temp_if_stale(&join(&gfx_dir, &entry.name), super::STALE_TEMP_AGE)
                    .unwrap_or(false)
            {
                temp_removed += 1;
            }
            continue;
        }
        if is_temp_file_name(&entry.name) {
            continue;
        }
        let file = entry.name;
        let dir_path = join(&gfx_dir, &file);
        let children = match fs.list_dir(&dir_path) {
            Ok(children) => children,
            Err(error) => {
                broken.push((
                    format!("{GFX_DIR}/{file}"),
                    format!("couldn't read the graphics folder: {error}"),
                ));
                continue;
            }
        };
        let mut ids = Vec::new();
        let mut bad_name = false;
        for child in children {
            if !child.is_dir && is_temp_file_name(&child.name) {
                if fs
                    .remove_temp_if_stale(&join(&dir_path, &child.name), super::STALE_TEMP_AGE)
                    .unwrap_or(false)
                {
                    temp_removed += 1;
                }
                continue;
            }
            if child.is_dir {
                continue;
            }
            if !child.name.ends_with(".png") {
                if child.name != "_meta.toml" {
                    broken.push((
                        format!("{GFX_DIR}/{file}/{}", child.name),
                        "unexpected file in a graphics folder".to_owned(),
                    ));
                }
                continue;
            }
            let stem = child.name.trim_end_matches(".png");
            match stem.parse::<u32>() {
                Ok(id) => ids.push(id),
                Err(_) => {
                    bad_name = true;
                    broken.push((
                        format!("{GFX_DIR}/{file}/{}", child.name),
                        format!(
                            "invalid bitmap file name `{}` (expected <id>.png)",
                            child.name
                        ),
                    ));
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            if bad_name {
                continue;
            }
            continue;
        }
        let meta_path = join(&dir_path, "_meta.toml");
        let relative_meta = format!("{GFX_DIR}/{file}/_meta.toml");
        if !fs.exists(&meta_path)? {
            broken.push((
                relative_meta,
                format!("missing _meta.toml for graphics file `{file}`"),
            ));
            continue;
        }
        let meta_bytes = match fs.read(&meta_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                broken.push((relative_meta, error.to_string()));
                continue;
            }
        };
        meta_files.insert(file.clone(), meta_bytes.clone());
        let (default, overrides) = match parse_gfx_meta(&meta_path, &meta_bytes) {
            Ok(parsed) => parsed,
            Err(error) => {
                let message = match error {
                    ProjectError::Parse { message, .. } => message,
                    other => other.to_string(),
                };
                meta_files.remove(&file);
                broken.push((relative_meta, message));
                continue;
            }
        };
        let mut bitmaps = BTreeMap::new();
        for id in ids {
            let format = overrides
                .get(&id)
                .cloned()
                .unwrap_or_else(|| default.clone());
            bitmaps.insert(
                id,
                GfxBitmap {
                    format,
                    pending_png: None,
                },
            );
        }
        store.files.insert(file, GfxFile { bitmaps });
    }
    Ok((store, meta_files, broken, temp_removed))
}

impl Project {
    /// The gfx file names in the project, sorted deterministically.
    pub fn gfx_file_names(&self) -> Vec<&str> {
        self.graphics.files.keys().map(String::as_str).collect()
    }

    /// The resource ids present in one gfx file.
    pub fn gfx_ids(&self, file: &str) -> Vec<u32> {
        self.graphics
            .files
            .get(file)
            .map(|gfx| gfx.bitmaps.keys().copied().collect())
            .unwrap_or_default()
    }

    /// The DIB format of one bitmap.
    pub fn gfx_format(&self, file: &str, id: u32) -> Option<&BitmapFormat> {
        self.graphics
            .files
            .get(file)
            .and_then(|gfx| gfx.bitmaps.get(&id))
            .map(|bitmap| &bitmap.format)
    }

    /// The DIB format shared by most bitmaps in one gfx library, used as the
    /// depth for bitmaps added or replaced from PNG/BMP (defaults to the
    /// canonical new 24-bit format when the library is empty or unknown).
    pub fn gfx_common_format(&self, file: &str) -> BitmapFormat {
        self.graphics
            .files
            .get(file)
            .map(|gfx| most_common_format(&gfx.bitmaps))
            .unwrap_or_else(BitmapFormat::default_new)
    }

    /// Reads the PNG bytes of one bitmap, from pending memory if it was just
    /// added/replaced, otherwise lazily through `fs`.
    pub fn gfx_png_bytes(
        &self,
        fs: &dyn Fs,
        root: &str,
        file: &str,
        id: u32,
    ) -> Result<Vec<u8>, ProjectError> {
        let bitmap = self
            .graphics
            .files
            .get(file)
            .and_then(|gfx| gfx.bitmaps.get(&id))
            .ok_or_else(|| ProjectError::Parse {
                path: format!("{GFX_DIR}/{file}/{id}.png"),
                message: "unknown graphics bitmap".to_owned(),
            })?;
        if let Some(png) = &bitmap.pending_png {
            return Ok(png.clone());
        }
        let relative = format!("{GFX_DIR}/{file}/{id}.png");
        let path = join(&join(&join(root, GFX_DIR), file), &format!("{id}.png"));
        let bytes = fs.read(&path)?;
        self.seen_content.record(&relative, &bytes);
        Ok(bytes)
    }

    /// Reads and decodes one bitmap's PNG into RGBA8 on demand.
    pub fn gfx_load_image(
        &self,
        fs: &dyn Fs,
        root: &str,
        file: &str,
        id: u32,
    ) -> Result<Rgba8Image, ProjectError> {
        let path = join(&join(&join(root, GFX_DIR), file), &format!("{id}.png"));
        let bytes = self.gfx_png_bytes(fs, root, file, id)?;
        decode_png(&bytes).map_err(|error| graphics_error(&path, error))
    }

    /// Inserts or replaces a bitmap from pre-encoded PNG bytes and marks it
    /// dirty for saving. The format is stored without side bytes.
    pub fn gfx_insert_png(&mut self, file: &str, id: u32, png: Vec<u8>, format: BitmapFormat) {
        self.touch();
        let gfx = self.graphics.files.entry(file.to_owned()).or_default();
        gfx.bitmaps.insert(
            id,
            GfxBitmap {
                format,
                pending_png: Some(png),
            },
        );
        let key = (file.to_owned(), id);
        self.dirty.gfx_pngs.insert(key.clone());
        self.dirty.deleted_gfx_pngs.remove(&key);
        self.dirty.deleted_gfx_meta.remove(file);
        self.dirty.gfx_meta.insert(file.to_owned());
    }

    /// Encodes RGBA8 pixels to a PNG and inserts the bitmap.
    pub fn gfx_insert_image(
        &mut self,
        file: &str,
        id: u32,
        image: &Rgba8Image,
        format: BitmapFormat,
    ) -> Result<(), ProjectError> {
        let path = format!("{GFX_DIR}/{file}/{id}.png");
        let png = encode_png(image).map_err(|error| graphics_error(&path, error))?;
        self.gfx_insert_png(file, id, png, format);
        Ok(())
    }

    /// Replaces the entire contents of one gfx file (used by the client
    /// importer), deleting ids that are no longer present and marking the
    /// remaining PNGs and `_meta.toml` dirty.
    pub fn gfx_replace_file(
        &mut self,
        file: &str,
        mut entries: Vec<(u32, Vec<u8>, BitmapFormat)>,
    ) -> Result<(), ProjectError> {
        entries.sort_by_key(|(id, _, _)| *id);
        for window in entries.windows(2) {
            if window[0].0 == window[1].0 {
                return Err(ProjectError::Parse {
                    path: format!("{GFX_DIR}/{file}"),
                    message: format!("duplicate gfx bitmap id {}", window[0].0),
                });
            }
        }
        if entries.is_empty() {
            self.gfx_remove_file(file);
            return Ok(());
        }
        let keep: BTreeSet<u32> = entries.iter().map(|(id, _, _)| *id).collect();
        let old_ids: Vec<u32> = self
            .graphics
            .files
            .get(file)
            .map(|gfx| gfx.bitmaps.keys().copied().collect())
            .unwrap_or_default();
        for id in old_ids {
            if !keep.contains(&id) {
                self.dirty.gfx_pngs.remove(&(file.to_owned(), id));
                self.dirty.deleted_gfx_pngs.insert((file.to_owned(), id));
            }
        }
        let mut bitmaps = BTreeMap::new();
        for (id, png, format) in entries {
            bitmaps.insert(
                id,
                GfxBitmap {
                    format,
                    pending_png: Some(png),
                },
            );
            let key = (file.to_owned(), id);
            self.dirty.gfx_pngs.insert(key.clone());
            self.dirty.deleted_gfx_pngs.remove(&key);
        }
        self.touch();
        self.graphics
            .files
            .insert(file.to_owned(), GfxFile { bitmaps });
        self.dirty.deleted_gfx_meta.remove(file);
        self.dirty.gfx_meta.insert(file.to_owned());
        Ok(())
    }

    /// Changes the DIB format of an existing bitmap without rewriting its PNG,
    /// marking only the gfx file's `_meta.toml` dirty.
    pub fn gfx_set_format(&mut self, file: &str, id: u32, format: BitmapFormat) -> bool {
        let changed = {
            let Some(bitmap) = self
                .graphics
                .files
                .get_mut(file)
                .and_then(|gfx| gfx.bitmaps.get_mut(&id))
            else {
                return false;
            };
            if bitmap.format == format {
                return true;
            }
            bitmap.format = format;
            true
        };
        if changed {
            self.touch();
            self.dirty.gfx_meta.insert(file.to_owned());
        }
        changed
    }

    /// Removes one bitmap and marks its PNG file for deletion.
    pub fn gfx_remove_bitmap(&mut self, file: &str, id: u32) -> bool {
        let removed = {
            let Some(gfx) = self.graphics.files.get_mut(file) else {
                return false;
            };
            if gfx.bitmaps.remove(&id).is_none() {
                return false;
            }
            gfx.bitmaps.is_empty()
        };
        self.touch();
        let key = (file.to_owned(), id);
        self.dirty.gfx_pngs.remove(&key);
        self.dirty.deleted_gfx_pngs.insert(key);
        if removed {
            self.graphics.files.shift_remove(file);
            self.dirty.gfx_meta.remove(file);
            self.dirty.deleted_gfx_meta.insert(file.to_owned());
        } else {
            self.dirty.gfx_meta.insert(file.to_owned());
        }
        true
    }

    /// Removes a whole gfx file and marks all of its PNGs and meta for deletion.
    pub fn gfx_remove_file(&mut self, file: &str) -> bool {
        let Some(gfx) = self.graphics.files.shift_remove(file) else {
            return false;
        };
        self.touch();
        for id in gfx.bitmaps.keys() {
            let key = (file.to_owned(), *id);
            self.dirty.gfx_pngs.remove(&key);
            self.dirty.deleted_gfx_pngs.insert(key);
        }
        self.dirty.gfx_meta.remove(file);
        self.dirty.deleted_gfx_meta.insert(file.to_owned());
        true
    }
}

/// Parsed `_meta.toml` metadata and raw content hash for one graphics library.
#[derive(Debug, Clone)]
pub(crate) struct GfxMetaFile {
    pub default: BitmapFormat,
    pub overrides: BTreeMap<u32, BitmapFormat>,
    pub hash: String,
}

impl GfxMetaFile {
    pub fn format_for(&self, id: u32) -> BitmapFormat {
        self.overrides
            .get(&id)
            .cloned()
            .unwrap_or_else(|| self.default.clone())
    }
}

/// Reads and parses one library's `_meta.toml`, returning `None` when absent.
pub(crate) fn load_gfx_meta_file(
    fs: &dyn Fs,
    root: &str,
    file: &str,
) -> Result<Option<GfxMetaFile>, ProjectError> {
    let meta_path = join(root, &format!("{GFX_DIR}/{file}/_meta.toml"));
    let bytes = match fs.read(&meta_path) {
        Ok(bytes) => bytes,
        Err(super::FsError::NotFound { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let hash = hash_bytes(&bytes);
    let (default, overrides) = parse_gfx_meta(&meta_path, &bytes)?;
    Ok(Some(GfxMetaFile {
        default,
        overrides,
        hash,
    }))
}

/// Reloads one graphics PNG from disk into the project model, returning
/// `(changed, removed)`. `meta` is the library's pre-parsed `_meta.toml` (if
/// any) so a batch of PNGs in one library parses metadata only once.
pub(crate) fn reload_gfx_bitmap(
    project: &mut Project,
    fs: &dyn Fs,
    root: &str,
    file: &str,
    id: u32,
    meta: Option<&GfxMetaFile>,
) -> Result<(bool, bool), ProjectError> {
    let relative = format!("{GFX_DIR}/{file}/{id}.png");
    let full = join(root, &relative);
    let key = (file.to_owned(), id);
    let dirty_had =
        project.dirty.gfx_pngs.contains(&key) || project.dirty.deleted_gfx_pngs.contains(&key);
    let bytes = match fs.read(&full) {
        Ok(bytes) => bytes,
        Err(super::FsError::NotFound { .. }) => {
            let existed = project
                .graphics
                .files
                .get_mut(file)
                .and_then(|gfx| gfx.bitmaps.remove(&id))
                .is_some();
            if project
                .graphics
                .files
                .get(file)
                .is_some_and(|gfx| gfx.bitmaps.is_empty())
            {
                project.graphics.files.shift_remove(file);
            }
            project.dirty.gfx_pngs.remove(&key);
            project.dirty.deleted_gfx_pngs.remove(&key);
            let baseline_changed = project.clean_content.remove(&relative).is_some();
            project.disk_baseline.remove(&relative);
            if existed || dirty_had || baseline_changed {
                project.touch();
            }
            return Ok((existed || dirty_had || baseline_changed, true));
        }
        Err(error) => return Err(error.into()),
    };
    let format = meta
        .map(|meta| meta.format_for(id))
        .or_else(|| {
            project
                .graphics
                .files
                .get(file)
                .and_then(|gfx| gfx.bitmaps.get(&id))
                .map(|bitmap| bitmap.format.clone())
        })
        .unwrap_or_else(BitmapFormat::default_new);
    let hash = hash_bytes(&bytes);
    project.seen_content.record(&relative, &bytes);
    let changed = project.clean_content.get(&relative) != Some(&hash) || dirty_had;
    let gfx = project.graphics.files.entry(file.to_owned()).or_default();
    gfx.bitmaps.insert(
        id,
        GfxBitmap {
            format,
            pending_png: None,
        },
    );
    project.dirty.gfx_pngs.remove(&key);
    project.dirty.deleted_gfx_pngs.remove(&key);
    // Discard a pending `_meta.toml` change only when the reloaded library's
    // canonical metadata now matches the clean baseline (other unsaved bitmap
    // formats in the same library keep the metadata dirty).
    if project.dirty.gfx_meta.contains(file) || project.dirty.deleted_gfx_meta.contains(file) {
        let meta_relative = format!("{GFX_DIR}/{file}/_meta.toml");
        if let Some(gfx) = project.graphics.files.get(file)
            && let Ok(Some(text)) = gfx_meta_toml(gfx)
            && project
                .clean_content
                .get(&meta_relative)
                .is_some_and(|hash| *hash == hash_bytes(text.as_bytes()))
        {
            project.dirty.gfx_meta.remove(file);
            project.dirty.deleted_gfx_meta.remove(file);
        }
    }
    project.clean_content.insert(relative.clone(), hash.clone());
    project.disk_baseline.insert(relative, hash);
    if changed {
        project.touch();
    }
    Ok((changed, false))
}

/// Reloads one graphics library's `_meta.toml` from disk, applying format
/// overrides to its bitmaps.
pub(crate) fn reload_gfx_meta(
    project: &mut Project,
    fs: &dyn Fs,
    root: &str,
    file: &str,
) -> Result<bool, ProjectError> {
    let relative = format!("{GFX_DIR}/{file}/_meta.toml");
    let dirty_had =
        project.dirty.gfx_meta.contains(file) || project.dirty.deleted_gfx_meta.contains(file);
    let loaded = load_gfx_meta_file(fs, root, file)?;
    let Some(meta) = loaded else {
        if project
            .graphics
            .files
            .get(file)
            .is_some_and(|gfx| !gfx.bitmaps.is_empty())
        {
            return Err(ProjectError::Parse {
                path: relative,
                message: "file was removed externally".to_owned(),
            });
        }
        let baseline_changed = project.clean_content.remove(&relative).is_some();
        project.disk_baseline.remove(&relative);
        project.dirty.gfx_meta.remove(file);
        project.dirty.deleted_gfx_meta.remove(file);
        if dirty_had || baseline_changed {
            project.touch();
        }
        return Ok(dirty_had || baseline_changed);
    };
    let mut changed = project.clean_content.get(&relative) != Some(&meta.hash) || dirty_had;
    if let Some(gfx) = project.graphics.files.get_mut(file) {
        for (id, bitmap) in &mut gfx.bitmaps {
            let format = meta.format_for(*id);
            if bitmap.format != format {
                bitmap.format = format;
                changed = true;
            }
        }
    }
    project.dirty.gfx_meta.remove(file);
    project.dirty.deleted_gfx_meta.remove(file);
    project
        .clean_content
        .insert(relative.clone(), meta.hash.clone());
    project.disk_baseline.insert(relative, meta.hash);
    if changed {
        project.touch();
    }
    Ok(changed)
}

fn graphics_error(path: &str, error: BitmapError) -> ProjectError {
    ProjectError::Parse {
        path: path.to_owned(),
        message: error.to_string(),
    }
}

impl Project {
    /// Records the on-disk content hash a graphics bitmap edit started from so
    /// Save can tell whether the file changed on disk since it was loaded.
    pub fn note_gfx_png_baseline(&mut self, file: &str, id: u32, before_png: Option<&[u8]>) {
        let relative = format!("{GFX_DIR}/{file}/{id}.png");
        if self.clean_content.contains_key(&relative) {
            return;
        }
        if let Some(bytes) = before_png {
            let hash = hash_bytes(bytes);
            self.clean_content.insert(relative.clone(), hash.clone());
            self.disk_baseline.insert(relative, hash);
        }
    }
}
