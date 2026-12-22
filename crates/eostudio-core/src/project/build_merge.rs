//! Merge of the small part of a background build back into the live project
//! (r2-files finding 1). A build works on a clone so it can export without
//! blocking editing; only the project metadata it really changes (the id lock
//! and manifest file hashes) is merged back, and never over a newer disk file
//! or on top of unsaved edits as a side effect.

use std::collections::BTreeMap;

use super::{
    BinaryFileMeta, Fs, IdLock, LOCK_FILE, MANIFEST_FILE, Project, ProjectError, hash_bytes,
};
use crate::keys::Key;

/// What [`Project::apply_build_changes`] merged and persisted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildMergeReport {
    /// The live id lock changed in memory.
    pub lock_changed: bool,
    /// The live manifest file metadata changed in memory.
    pub manifest_changed: bool,
    /// The merged id lock was written to disk.
    pub saved_lock: bool,
    /// The merged manifest was written to disk.
    pub saved_manifest: bool,
    /// The user had unsaved edits to the lock, so it was merged in memory and
    /// left dirty for the next save instead of being written by the build.
    pub lock_kept_dirty: bool,
    /// The user had unsaved edits to the manifest, so it was merged in memory and
    /// left dirty for the next save instead of being written by the build.
    pub manifest_kept_dirty: bool,
}

impl Project {
    fn persist_build_metadata(
        &mut self,
        fs: &dyn Fs,
        root: &str,
        relative: &str,
        bytes: &[u8],
    ) -> Result<bool, ProjectError> {
        let full = super::join(root, relative);
        let matches_clean = match self.disk_baseline.get(relative) {
            Some(hash) => fs.read(&full).is_ok_and(|disk| hash_bytes(&disk) == *hash),
            None => matches!(fs.exists(&full), Ok(false)),
        };
        if !matches_clean {
            return Ok(false);
        }
        super::write_if_changed(fs, &full, bytes)?;
        let hash = hash_bytes(bytes);
        self.clean_content.insert(relative.to_owned(), hash.clone());
        self.disk_baseline.insert(relative.to_owned(), hash.clone());
        self.saved_content.insert(relative.to_owned(), Some(hash));
        Ok(true)
    }

    /// Merges the build's project-metadata changes (`base_*` captured when the
    /// build began, `built_*` after it ran) into this live project, then writes
    /// only the lock/manifest metadata the build itself changed.
    ///
    /// Edits made while the build ran are preserved: user-created records keep
    /// their (unassigned) ids, deleted keys are not resurrected, renamed keys
    /// inherit build id changes under their new name, and user edits to manifest
    /// targets/graphics names are left alone. Unsaved user edits are never
    /// written as a side effect; if the lock or manifest itself is dirty (or
    /// changed on disk externally) it is left dirty for the user's next save.
    pub fn apply_build_changes(
        &mut self,
        fs: &dyn Fs,
        root: &str,
        base_lock: &IdLock,
        built_lock: &IdLock,
        base_files: &BTreeMap<String, BinaryFileMeta>,
        built_files: &BTreeMap<String, BinaryFileMeta>,
    ) -> Result<BuildMergeReport, ProjectError> {
        let mut report = BuildMergeReport::default();
        let lock_was_dirty = self.dirty.lock;
        let manifest_was_dirty = self.dirty.manifest;

        if built_lock != base_lock {
            let tables = &self.tables;
            let maps = &self.map_documents;
            let quests = &self.quests;
            let contains = |table: &str, key: &Key| match table {
                "maps" => maps.contains_key(key),
                "quests" => quests.contains_key(key),
                _ => tables
                    .get(table)
                    .is_some_and(|records| records.contains_key(key)),
            };
            if self.lock.merge_build(base_lock, built_lock, &contains) {
                self.touch();
                report.lock_changed = true;
            }
        }

        for (path, built) in built_files {
            let Some(base) = base_files.get(path) else {
                if self.manifest.files.get(path) != Some(built) {
                    self.manifest.files.insert(path.clone(), built.clone());
                    report.manifest_changed = true;
                }
                continue;
            };
            if base == built {
                continue;
            }
            let Some(live) = self.manifest.files.get(path).cloned() else {
                self.manifest.files.insert(path.clone(), built.clone());
                report.manifest_changed = true;
                continue;
            };
            let mut merged = live;
            let mut changed = false;
            if built.checksums != base.checksums && merged.checksums != built.checksums {
                merged.checksums = built.checksums.clone();
                changed = true;
            }
            if built.version != base.version && merged.version != built.version {
                merged.version = built.version;
                changed = true;
            }
            if built.content_hash != base.content_hash && merged.content_hash != built.content_hash
            {
                merged.content_hash = built.content_hash.clone();
                changed = true;
            }
            if built.order != base.order && merged.order != built.order {
                merged.order = built.order.clone();
                changed = true;
            }
            if built.eof != base.eof && merged.eof != built.eof {
                merged.eof = built.eof.clone();
                changed = true;
            }
            if changed {
                self.manifest.files.insert(path.clone(), merged);
                report.manifest_changed = true;
            }
        }
        for (path, base) in base_files {
            if built_files.contains_key(path) {
                continue;
            }
            if self.manifest.files.get(path) == Some(base)
                && self.manifest.files.remove(path).is_some()
            {
                report.manifest_changed = true;
            }
        }
        if report.manifest_changed {
            self.touch();
        }

        let mut wrote = false;
        if report.lock_changed {
            if lock_was_dirty {
                self.dirty.lock = true;
                report.lock_kept_dirty = true;
            } else {
                let text = self.lock.to_toml();
                if self.persist_build_metadata(fs, root, LOCK_FILE, text.as_bytes())? {
                    self.dirty.lock = false;
                    report.saved_lock = true;
                    wrote = true;
                } else {
                    self.dirty.lock = true;
                    report.lock_kept_dirty = true;
                }
            }
        }
        if report.manifest_changed {
            if manifest_was_dirty {
                self.dirty.manifest = true;
                report.manifest_kept_dirty = true;
            } else {
                let text = self.manifest.to_toml();
                if self.persist_build_metadata(fs, root, MANIFEST_FILE, text.as_bytes())? {
                    self.dirty.manifest = false;
                    report.saved_manifest = true;
                    wrote = true;
                } else {
                    self.dirty.manifest = true;
                    report.manifest_kept_dirty = true;
                }
            }
        }
        if wrote {
            self.save_generation = self.save_generation.wrapping_add(1);
        }
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{MemoryFs, Project};
    use crate::record::Value;

    fn key(name: &str) -> Key {
        Key::new(name).expect("valid key")
    }

    fn item_project(names: &[&str]) -> Project {
        let mut project = Project::from_preset("0.3.x", "Merge").unwrap();
        let schema = project.schema("items").unwrap().clone();
        for name in names {
            let mut record = crate::project::blank_record(&schema);
            record.insert("name".into(), Value::Str((*name).to_owned()));
            project.insert_record("items", key(name), record);
        }
        project
    }

    #[test]
    fn build_merge_preserves_edits_and_ignores_deleted_or_renamed_records() {
        let fs = MemoryFs::new();
        let mut live = item_project(&["alpha", "beta", "gamma"]);
        live.lock
            .assign("items", &[key("alpha"), key("beta"), key("gamma")]);
        live.save(&fs, "proj").unwrap();
        let mut live = Project::load(&fs, "proj").unwrap();
        let base_lock = live.lock.clone();
        let base_files = live.manifest.files.clone();
        let mut built = live.clone();
        crate::idlock::IdLock::assign_with_policy(
            &mut built.lock,
            "items",
            &[key("alpha"), key("gamma")],
            crate::idlock::IdPolicy::Compact,
        );
        // User meanwhile deletes beta and renames gamma -> delta (keeping its id),
        // and creates epsilon (no locked id yet).
        live.remove_record("items", &key("beta"));
        let index = live.tables["items"].get_index_of(&key("gamma")).unwrap();
        let gamma = live.tables["items"].shift_remove(&key("gamma")).unwrap();
        live.tables
            .get_mut("items")
            .unwrap()
            .shift_insert(index, key("delta"), gamma);
        live.lock.rename("items", &key("gamma"), &key("delta"));
        let mut epsilon = crate::project::blank_record(live.schema("items").unwrap());
        epsilon.insert("name".into(), Value::Str("epsilon".to_owned()));
        live.insert_record("items", key("epsilon"), epsilon);
        live.mark_manifest_dirty();

        let report = live
            .apply_build_changes(
                &fs,
                "proj",
                &base_lock,
                &built.lock,
                &base_files,
                &built.manifest.files,
            )
            .unwrap();
        assert!(report.lock_changed);
        assert!(!report.lock_kept_dirty);
        assert!(report.saved_lock);
        let table = live.lock.table("items").unwrap();
        assert_eq!(table.id_of(&key("alpha")), Some(1));
        assert_eq!(table.id_of(&key("delta")), Some(2));
        assert_eq!(
            table.id_of(&key("beta")),
            None,
            "deleted key not resurrected"
        );
        assert_eq!(table.id_of(&key("epsilon")), None, "new key untouched");
        assert!(live.tables["items"].contains_key(&key("alpha")));
        assert!(live.tables["items"].contains_key(&key("delta")));
        assert!(live.tables["items"].contains_key(&key("epsilon")));
    }

    #[test]
    fn build_merge_does_not_save_unsaved_edits_or_overwrite_saved_files() {
        let fs = MemoryFs::new();
        let mut live = item_project(&["alpha", "beta"]);
        live.lock.assign("items", &[key("alpha"), key("beta")]);
        live.save(&fs, "proj").unwrap();
        let mut live = Project::load(&fs, "proj").unwrap();
        let mut gamma = crate::project::blank_record(live.schema("items").unwrap());
        gamma.insert("name".into(), Value::Str("Gamma".to_owned()));
        live.insert_record("items", key("gamma"), gamma);
        let base_lock = live.lock.clone();
        let base_files = live.manifest.files.clone();
        let mut built = live.clone();
        built
            .lock
            .assign("items", &[key("alpha"), key("beta"), key("gamma")]);
        // User has another unsaved record edit when the build finishes.
        live.record_mut("items", &key("alpha"))
            .unwrap()
            .insert("name".into(), Value::Str("Mine".to_owned()));
        let before = fs.snapshot();
        let report = live
            .apply_build_changes(
                &fs,
                "proj",
                &base_lock,
                &built.lock,
                &base_files,
                &built.manifest.files,
            )
            .unwrap();
        assert!(report.saved_lock);
        let after = fs.snapshot();
        assert_eq!(
            after.get("proj/items/alpha.toml"),
            before.get("proj/items/alpha.toml")
        );
        assert!(live.is_dirty(), "unsaved record edit stays dirty");
        assert!(live.save_conflicts(&fs, "proj").is_empty());
    }
}
