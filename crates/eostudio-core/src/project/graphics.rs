//! Lazily loaded graphics store for a project (M2.4, DESIGN.md §4.1).
//!
//! A gfx file (`gfx0901`) maps resource ids to PNG files under
//! `gfx/<file>/<id>.png`. Project load reads only the directory listing and
//! `_meta.toml` (the file's most common [`BitmapFormat`] plus per-id
//! overrides); PNG bytes are read and decoded on demand through [`Fs`].
//!
//! Only format data is stored. DIB junk side bytes (non-zero row padding, the
//! unused 16-bpp high bit and trailing bytes) are dropped on import; see
//! `docs/egf.md`.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_egf::bitmap::{BitmapError, BitmapFormat, Rgba8Image};
use eostudio_egf::png::{decode_png, encode_png};
use indexmap::IndexMap;
use serde::Deserialize;

use crate::gfx_layers::{self, GfxFrameLayers, GfxLayer, GfxLayerKey, StaleGfxLayer};
use crate::gfx_paint::PaintKey;
use crate::gfx_sheet;

use super::fs::{Fs, is_temp_file_name};
use super::{
    GFX_DIR, OUTSIDE_LINK_MESSAGE, Project, ProjectError, hash_bytes, join, link_is_outside,
};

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
    if link_is_outside(fs, root, &gfx_dir) {
        broken.push((GFX_DIR.to_owned(), OUTSIDE_LINK_MESSAGE.to_owned()));
        return Ok((store, meta_files, broken, temp_removed));
    }
    if !fs.exists(&gfx_dir)? {
        return Ok((store, meta_files, broken, temp_removed));
    }
    let mut entries = fs.list_dir(&gfx_dir)?;
    entries.sort_by(|left, right| left.name.cmp(&right.name));
    for entry in entries {
        let entry_path = join(&gfx_dir, &entry.name);
        if entry.is_link && link_is_outside(fs, root, &entry_path) {
            broken.push((
                format!("{GFX_DIR}/{}", entry.name),
                OUTSIDE_LINK_MESSAGE.to_owned(),
            ));
            continue;
        }
        if !entry.is_dir {
            if is_temp_file_name(&entry.name)
                && fs
                    .remove_temp_if_stale(&entry_path, super::STALE_TEMP_AGE)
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
        let dir_path = entry_path;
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
            let child_path = join(&dir_path, &child.name);
            if child.is_link && link_is_outside(fs, root, &child_path) {
                broken.push((
                    format!("{GFX_DIR}/{file}/{}", child.name),
                    OUTSIDE_LINK_MESSAGE.to_owned(),
                ));
                continue;
            }
            if !child.is_dir && is_temp_file_name(&child.name) {
                if fs
                    .remove_temp_if_stale(&child_path, super::STALE_TEMP_AGE)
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

    /// Whether the project contains a graphics library file at all. An
    /// absent library is different from a library that exists but lacks one
    /// entry: validation warns once for an absent library instead of
    /// reporting every reference to it as a missing graphic.
    pub fn gfx_library_exists(&self, file: &str) -> bool {
        self.graphics.files.contains_key(file)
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
        if link_is_outside(fs, root, &path) {
            return Err(ProjectError::Fs(super::outside_link_error(&relative)));
        }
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

/// Parsed content of one frame's layer files, ready for the project store.
pub(crate) enum LoadedFrameLayers {
    Valid {
        frame: GfxFrameLayers,
        /// Actual bytes read from disk, keyed by project-relative path.
        disk_bytes: BTreeMap<String, Vec<u8>>,
        /// Canonical bytes written on save, keyed by project-relative path.
        canonical_bytes: BTreeMap<String, Vec<u8>>,
    },
    /// The layer files exist but no longer describe the flattened frame pixels
    /// (or the frame no longer exists): the flattened picture wins.
    Stale(String),
    /// The layer files could not be parsed or decoded.
    Malformed(String),
}

/// Reads and validates one frame's layer stack from `fs`, comparing its
/// flattened visible layers with the current resource frame pixels.
pub(crate) fn read_frame_layers(
    fs: &dyn Fs,
    root: &str,
    graphics: &GraphicsStore,
    key: &GfxLayerKey,
) -> LoadedFrameLayers {
    let toml_relative = gfx_layers::layer_toml_path(key);
    let toml_full = join(root, &toml_relative);
    let toml_bytes = match fs.read(&toml_full) {
        Ok(bytes) => bytes,
        Err(error) => return LoadedFrameLayers::Malformed(error.to_string()),
    };
    let toml_text = match String::from_utf8(toml_bytes.clone()) {
        Ok(text) => text,
        Err(error) => {
            return LoadedFrameLayers::Malformed(format!("layer file is not UTF-8: {error}"));
        }
    };
    let (rect, layer_meta) = match gfx_layers::parse_layers_toml(key, &toml_text) {
        Ok(parsed) => parsed,
        Err(error) => return LoadedFrameLayers::Malformed(error),
    };
    if graphics
        .files
        .get(&key.file)
        .and_then(|gfx| gfx.bitmaps.get(&key.resource))
        .is_none()
    {
        return LoadedFrameLayers::Stale("the frame bitmap is missing".to_owned());
    }
    let resource_relative = format!("{GFX_DIR}/{}/{}.png", key.file, key.resource);
    let resource_full = join(root, &resource_relative);
    let resource_bytes = match fs.read(&resource_full) {
        Ok(bytes) => bytes,
        Err(_) => {
            return LoadedFrameLayers::Stale("the frame bitmap is missing".to_owned());
        }
    };
    let resource_image = match decode_png(&resource_bytes) {
        Ok(image) => image,
        Err(error) => {
            return LoadedFrameLayers::Malformed(format!("frame bitmap is unreadable: {error}"));
        }
    };
    let layout = gfx_sheet::resource_layout(
        &key.file,
        key.entry_id,
        key.resource,
        resource_image.width,
        resource_image.height,
    );
    let Some(frame_slice) = layout.frames.get(key.slice) else {
        return LoadedFrameLayers::Stale("the frame no longer exists".to_owned());
    };
    if frame_slice.rect != rect {
        return LoadedFrameLayers::Stale("the frame layout changed".to_owned());
    }
    let Some(frame_pixels) = gfx_sheet::slice_image(&resource_image, frame_slice.rect) else {
        return LoadedFrameLayers::Stale("the frame no longer fits its bitmap".to_owned());
    };
    let mut disk_bytes = BTreeMap::new();
    let mut canonical_bytes = BTreeMap::new();
    disk_bytes.insert(toml_relative.clone(), toml_bytes);
    let mut layers = Vec::with_capacity(layer_meta.len());
    for (index, (name, visible)) in layer_meta.into_iter().enumerate() {
        let png_relative = gfx_layers::layer_png_path(key, index);
        let png_full = join(root, &png_relative);
        let png_bytes = match fs.read(&png_full) {
            Ok(bytes) => bytes,
            Err(error) => return LoadedFrameLayers::Malformed(error.to_string()),
        };
        let image = match decode_png(&png_bytes) {
            Ok(image) => image,
            Err(error) => {
                return LoadedFrameLayers::Malformed(format!(
                    "layer {index} PNG is unreadable: {error}"
                ));
            }
        };
        if image.width != rect.width || image.height != rect.height {
            return LoadedFrameLayers::Stale(format!(
                "layer {index} is {} \u{00d7} {}, expected {} \u{00d7} {}",
                image.width, image.height, rect.width, rect.height
            ));
        }
        disk_bytes.insert(png_relative.clone(), png_bytes);
        let canonical = match encode_png(&image) {
            Ok(bytes) => bytes,
            Err(error) => {
                return LoadedFrameLayers::Malformed(format!(
                    "layer {index} PNG could not be re-encoded: {error}"
                ));
            }
        };
        canonical_bytes.insert(png_relative, canonical);
        layers.push(GfxLayer {
            name,
            visible,
            image,
        });
    }
    let frame = GfxFrameLayers { rect, layers };
    if !frame.needs_layer_file() {
        return LoadedFrameLayers::Stale("a single plain layer needs no layer file".to_owned());
    }
    let resource_key = PaintKey::for_resource(&key.file, key.resource, Some(&resource_image));
    let flattened = gfx_layers::flatten_layers(&frame, resource_key);
    if flattened != frame_pixels {
        return LoadedFrameLayers::Stale(
            "the layers no longer match the flattened frame picture".to_owned(),
        );
    }
    let canonical_toml = gfx_layers::layers_toml(key, &frame).into_bytes();
    canonical_bytes.insert(toml_relative, canonical_toml);
    LoadedFrameLayers::Valid {
        frame,
        disk_bytes,
        canonical_bytes,
    }
}

/// Result of scanning `gfx/*/layers/` at project load.
pub(crate) struct LoadedGfxLayers {
    pub frames: IndexMap<GfxLayerKey, GfxFrameLayers>,
    pub disk_bytes: BTreeMap<String, Vec<u8>>,
    pub canonical_bytes: BTreeMap<String, Vec<u8>>,
    pub broken: Vec<(String, String)>,
    pub stale: Vec<StaleGfxLayer>,
    pub stale_delete: BTreeSet<String>,
}

/// Loads every frame layer stack under `gfx/*/layers/`, validating each one
/// against its flattened resource frame.
pub(crate) fn load_gfx_layers(
    fs: &dyn Fs,
    root: &str,
    graphics: &GraphicsStore,
) -> Result<LoadedGfxLayers, ProjectError> {
    let mut loaded = LoadedGfxLayers {
        frames: IndexMap::new(),
        disk_bytes: BTreeMap::new(),
        canonical_bytes: BTreeMap::new(),
        broken: Vec::new(),
        stale: Vec::new(),
        stale_delete: BTreeSet::new(),
    };
    let mut file_set: BTreeSet<String> = graphics.files.keys().cloned().collect();
    let gfx_full = join(root, GFX_DIR);
    if !link_is_outside(fs, root, &gfx_full) && fs.exists(&gfx_full)? {
        for entry in fs.list_dir(&gfx_full)? {
            if entry.is_dir && !is_temp_file_name(&entry.name) {
                let path = join(&gfx_full, &entry.name);
                if !(entry.is_link && link_is_outside(fs, root, &path)) {
                    file_set.insert(entry.name);
                }
            }
        }
    }
    let files: Vec<String> = file_set.into_iter().collect();
    let mut keys: Vec<GfxLayerKey> = Vec::new();
    let mut files_by_key: BTreeMap<GfxLayerKey, Vec<String>> = BTreeMap::new();
    for file in files {
        let layers_dir = format!("{GFX_DIR}/{file}/layers");
        let layers_full = join(root, &layers_dir);
        if link_is_outside(fs, root, &layers_full) {
            loaded
                .broken
                .push((layers_dir, OUTSIDE_LINK_MESSAGE.to_owned()));
            continue;
        }
        if !fs.exists(&layers_full)? {
            continue;
        }
        for entry in fs.list_dir(&layers_full)? {
            let entry_path = join(&layers_full, &entry.name);
            if entry.is_link && link_is_outside(fs, root, &entry_path) {
                loaded.broken.push((
                    format!("{layers_dir}/{}", entry.name),
                    OUTSIDE_LINK_MESSAGE.to_owned(),
                ));
                continue;
            }
            if !entry.is_dir || is_temp_file_name(&entry.name) {
                continue;
            }
            let Ok(entry_id) = entry.name.parse::<u32>() else {
                continue;
            };
            let entry_dir = format!("{layers_dir}/{}", entry.name);
            let entry_full = join(root, &entry_dir);
            let Ok(children) = fs.list_dir(&entry_full) else {
                continue;
            };
            for child in children {
                let child_path = join(&entry_full, &child.name);
                if child.is_link && link_is_outside(fs, root, &child_path) {
                    loaded.broken.push((
                        format!("{entry_dir}/{}", child.name),
                        OUTSIDE_LINK_MESSAGE.to_owned(),
                    ));
                    continue;
                }
                if child.is_dir || is_temp_file_name(&child.name) {
                    continue;
                }
                let relative = format!("{entry_dir}/{}", child.name);
                let Some(parsed) = gfx_layers::parse_layer_path(&relative) else {
                    loaded.broken.push((
                        relative,
                        "unexpected file in a frame layers folder".to_owned(),
                    ));
                    continue;
                };
                let key = match parsed {
                    gfx_layers::LayerPath::Toml(key) => {
                        if key.entry_id != entry_id {
                            loaded.broken.push((
                                relative,
                                "layer file name does not match its folder".to_owned(),
                            ));
                            continue;
                        }
                        keys.push(key.clone());
                        key
                    }
                    gfx_layers::LayerPath::Png { key, .. } => key,
                };
                files_by_key.entry(key).or_default().push(relative);
            }
        }
    }
    keys.sort();
    keys.dedup();
    for key in keys {
        match read_frame_layers(fs, root, graphics, &key) {
            LoadedFrameLayers::Valid {
                frame,
                disk_bytes,
                canonical_bytes,
            } => {
                loaded.frames.insert(key.clone(), frame);
                loaded.disk_bytes.extend(disk_bytes);
                loaded.canonical_bytes.extend(canonical_bytes);
            }
            LoadedFrameLayers::Stale(reason) => {
                loaded.stale.push(StaleGfxLayer {
                    key: key.clone(),
                    reason: reason.clone(),
                });
                let toml_path = gfx_layers::layer_toml_path(&key);
                loaded.stale_delete.insert(toml_path);
                if let Some(paths) = files_by_key.get(&key) {
                    for path in paths {
                        loaded.stale_delete.insert(path.clone());
                        if let Ok(bytes) = fs.read(&join(root, path)) {
                            loaded.disk_bytes.insert(path.clone(), bytes.clone());
                            loaded.canonical_bytes.insert(path.clone(), bytes);
                        }
                    }
                }
            }
            LoadedFrameLayers::Malformed(message) => {
                let path = gfx_layers::layer_toml_path(&key);
                loaded
                    .broken
                    .push((path, format!("invalid frame layers: {message}")));
            }
        }
    }
    Ok(loaded)
}

/// Canonical bytes for one layer stack, keyed by project-relative path.
pub(crate) fn frame_layer_bytes(
    key: &GfxLayerKey,
    frame: &GfxFrameLayers,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut out = BTreeMap::new();
    out.insert(
        gfx_layers::layer_toml_path(key),
        gfx_layers::layers_toml(key, frame).into_bytes(),
    );
    for (index, layer) in frame.layers.iter().enumerate() {
        let png = encode_png(&layer.image)
            .map_err(|error| format!("could not encode layer {}: {error}", index + 1))?;
        out.insert(gfx_layers::layer_png_path(key, index), png);
    }
    Ok(out)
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

    /// The saved layer stack of one frame, if it has one.
    pub fn gfx_frame_layers(&self, key: &GfxLayerKey) -> Option<&GfxFrameLayers> {
        self.gfx_layers.get(key)
    }

    /// Layer stack keys belonging to one resource bitmap.
    pub fn gfx_layer_keys_for_resource(&self, file: &str, resource: u32) -> Vec<GfxLayerKey> {
        self.gfx_layers
            .keys()
            .filter(|key| key.file == file && key.resource == resource)
            .cloned()
            .collect()
    }

    /// Replaces one frame's stored layer stack and updates the file dirty sets.
    /// A `None` frame (or a plain single layer) removes the layer file.
    pub(crate) fn set_gfx_frame_layers(&mut self, key: GfxLayerKey, frame: Option<GfxFrameLayers>) {
        let old_paths: BTreeSet<String> = self
            .gfx_layers
            .get(&key)
            .map(|old| gfx_layers::layer_stack_paths(&key, old.layers.len()))
            .unwrap_or_default();
        let new_frame = frame.filter(GfxFrameLayers::needs_layer_file);
        let new_paths: BTreeSet<String> = new_frame
            .as_ref()
            .map(|frame| gfx_layers::layer_stack_paths(&key, frame.layers.len()))
            .unwrap_or_default();
        for path in &new_paths {
            self.dirty.deleted_gfx_layer_files.remove(path);
            self.dirty.gfx_layer_files.insert(path.clone());
        }
        for path in &old_paths {
            if !new_paths.contains(path) {
                self.dirty.gfx_layer_files.remove(path);
                self.dirty.deleted_gfx_layer_files.insert(path.clone());
            }
        }
        if let Some(frame) = new_frame {
            self.gfx_layers.insert(key, frame);
        } else {
            self.gfx_layers.shift_remove(&key);
        }
        self.touch();
    }

    /// Drops one frame's layer stack because its flattened picture changed,
    /// scheduling its files for deletion and recording a plain-language notice.
    pub(crate) fn drop_gfx_layers_for_key(&mut self, key: &GfxLayerKey, reason: &str) -> bool {
        let Some(frame) = self.gfx_layers.shift_remove(key) else {
            return false;
        };
        for path in gfx_layers::layer_stack_paths(key, frame.layers.len()) {
            self.dirty.gfx_layer_files.remove(&path);
            self.dirty.deleted_gfx_layer_files.insert(path);
        }
        let _ = reason;
        self.gfx_layer_notices
            .push((key.file.clone(), key.entry_id));
        self.touch();
        true
    }

    /// Drops any layer stacks for `(file, resource)` that no longer flatten to
    /// `image` (for example after replacing or clearing the frame).
    pub(crate) fn drop_stale_gfx_layers_for_image(
        &mut self,
        file: &str,
        resource: u32,
        image: &Rgba8Image,
    ) -> Vec<GfxLayerKey> {
        let keys = self.gfx_layer_keys_for_resource(file, resource);
        let mut dropped = Vec::new();
        let resource_key = PaintKey::for_resource(file, resource, Some(image));
        for key in keys {
            let valid = self.gfx_layers.get(&key).is_some_and(|frame| {
                let layout = gfx_sheet::resource_layout(
                    file,
                    key.entry_id,
                    resource,
                    image.width,
                    image.height,
                );
                layout.frames.get(key.slice).is_some_and(|slice| {
                    slice.rect == frame.rect
                        && gfx_sheet::slice_image(image, slice.rect).is_some_and(|pixels| {
                            gfx_layers::flatten_layers(frame, resource_key) == pixels
                        })
                })
            });
            if !valid {
                self.drop_gfx_layers_for_key(
                    &key,
                    "the frame picture was replaced and no longer matches its layers",
                );
                dropped.push(key);
            }
        }
        dropped
    }

    /// Drops all layer stacks belonging to a resource bitmap that was removed.
    pub(crate) fn drop_gfx_layers_for_resource(
        &mut self,
        file: &str,
        resource: u32,
    ) -> Vec<GfxLayerKey> {
        let keys = self.gfx_layer_keys_for_resource(file, resource);
        for key in &keys {
            self.drop_gfx_layers_for_key(key, "the frame picture was removed");
        }
        keys
    }

    /// Canonical bytes of one dirty layer file path (TOML or PNG), or `None`
    /// when the model no longer holds it or it cannot be encoded.
    pub(crate) fn gfx_layer_file_bytes(&self, path: &str) -> Option<Vec<u8>> {
        match gfx_layers::parse_layer_path(path)? {
            gfx_layers::LayerPath::Toml(key) => {
                let frame = self.gfx_layers.get(&key)?;
                Some(gfx_layers::layers_toml(&key, frame).into_bytes())
            }
            gfx_layers::LayerPath::Png { key, index } => {
                let frame = self.gfx_layers.get(&key)?;
                let layer = frame.layers.get(index)?;
                encode_png(&layer.image).ok()
            }
        }
    }

    /// Whether saved graphics layers were dropped since the last call.
    pub fn has_gfx_layer_notices(&self) -> bool {
        !self.gfx_layer_notices.is_empty()
    }

    /// Graphics entries whose saved layers were dropped since the last call.
    pub fn take_gfx_layer_notices(&mut self) -> Vec<(String, u32)> {
        std::mem::take(&mut self.gfx_layer_notices)
    }
}
