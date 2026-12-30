//! Keeps the manifest's per-file metadata in step with schema edits.
//!
//! The manifest (`eostudio.toml`) stores, per exported binary file, the
//! carried header values (`checksums`, `version`), the record `content_hash`,
//! an optional `order` list and the raw trailing `eof` record. Schema edits
//! migrate the `eof` record like every other record, follow a layout's file
//! name when it changes, and drop header values a changed header no longer
//! fits. Unknown entries inside a stored `eof` table are kept.

use std::collections::BTreeMap;

use crate::project::{BinaryFileMeta, Project};
use crate::record::stored::migrate_stored_table;
use crate::schema::{
    FileEntry, FileMap, HeaderRole, Layout, LayoutKind, ScalarEncoding, Schema,
    file_entry_for_layout,
};

/// Migrates every manifest file entry belonging to `table` from `before` to
/// `after`. Returns whether anything changed; the caller marks the manifest
/// dirty.
pub(crate) fn migrate_manifest_for_schema(
    project: &mut Project,
    table: &str,
    before: &Schema,
    after: &Schema,
    infer_renames: bool,
) -> bool {
    let old_map = FileMap::from_schemas(project.schemas.values());
    let before_entries = schema_entries(before);
    let after_entries = schema_entries(after);

    struct Update {
        old_path: String,
        target: Option<String>,
        meta: BinaryFileMeta,
        layout: String,
    }

    let paths: Vec<String> = project.manifest.files.keys().cloned().collect();
    let mut updates = Vec::new();
    for path in paths {
        let Some(matched) = old_map.classify(&path) else {
            continue;
        };
        if matched.table != table {
            continue;
        }
        let Some(meta) = project.manifest.files.get(&path).cloned() else {
            continue;
        };
        let old_entry = before_entries
            .get(&matched.layout)
            .cloned()
            .unwrap_or_else(|| matched.entry.clone());
        let target = match after_entries.get(&matched.layout) {
            None => None,
            Some(entry) => {
                if entry.file == old_entry.file && entry.split == old_entry.split {
                    Some(path.clone())
                } else if entry.split.is_some() {
                    Some(entry.part_path(matched.part))
                } else if matched.part == 1 || meta.eof.is_some() {
                    Some(entry.file.clone())
                } else {
                    None
                }
            }
        };
        updates.push(Update {
            old_path: path,
            target,
            meta,
            layout: matched.layout,
        });
    }
    if updates.is_empty() {
        return false;
    }

    for update in &updates {
        project.manifest.files.remove(&update.old_path);
    }
    let mut changed = false;
    for mut update in updates {
        let Some(target) = update.target else {
            changed = true;
            continue;
        };
        if let Some(eof) = update.meta.eof.as_mut()
            && migrate_stored_table(eof, before, after, infer_renames)
        {
            changed = true;
        }
        if let (Some(old_layout), Some(new_layout)) =
            (before.layout(&update.layout), after.layout(&update.layout))
            && sync_header_meta(&mut update.meta, old_layout, new_layout)
        {
            changed = true;
        }
        if target != update.old_path {
            changed = true;
        }
        match project.manifest.files.get_mut(&target) {
            Some(existing) => {
                if existing.eof.is_none() && update.meta.eof.is_some() {
                    existing.eof = update.meta.eof.take();
                    changed = true;
                }
            }
            None => {
                project.manifest.files.insert(target, update.meta);
            }
        }
    }
    changed
}

fn schema_entries(schema: &Schema) -> BTreeMap<String, FileEntry> {
    let mut out = BTreeMap::new();
    for (layout_name, layout) in &schema.layouts {
        if layout.kind != LayoutKind::Records {
            continue;
        }
        if let Some(entry) = file_entry_for_layout(schema, layout_name, layout) {
            out.insert(layout_name.clone(), entry);
        }
    }
    out
}

fn sync_header_meta(meta: &mut BinaryFileMeta, old: &Layout, new: &Layout) -> bool {
    let mut changed = false;
    let old_checksums: Vec<ScalarEncoding> = old
        .header
        .items
        .iter()
        .filter(|item| item.role == HeaderRole::Checksum)
        .map(|item| item.encoding)
        .collect();
    let new_checksums: Vec<ScalarEncoding> = new
        .header
        .items
        .iter()
        .filter(|item| item.role == HeaderRole::Checksum)
        .map(|item| item.encoding)
        .collect();
    if old_checksums != new_checksums && !meta.checksums.is_empty() {
        meta.checksums.clear();
        changed = true;
    }
    let old_version = old
        .header
        .items
        .iter()
        .find(|item| item.role == HeaderRole::Version)
        .map(|item| item.encoding);
    let new_version = new
        .header
        .items
        .iter()
        .find(|item| item.role == HeaderRole::Version)
        .map(|item| item.encoding);
    match new_version {
        None => {
            if meta.version.take().is_some() {
                changed = true;
            }
        }
        Some(encoding) => match (old_version, meta.version) {
            (None, Some(_)) => {
                meta.version = None;
                changed = true;
            }
            (Some(_), Some(value)) if value < 0 || value > encoding.max_value() => {
                meta.version = None;
                changed = true;
            }
            _ => {}
        },
    }
    changed
}
