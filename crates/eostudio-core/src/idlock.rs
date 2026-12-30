//! The id lock: stable numeric ids for record keys, per table (DESIGN.md §4.3).
//!
//! # Canonical file format
//!
//! `ids.lock.toml` has one `[<table>]` section per table, sorted by table name. Inside each
//! section, every `key = id` entry is sorted by ascending id, and the final entry is
//! `_high_water = N` — the highest id ever assigned in that table. Keys match
//! `[a-z0-9][a-z0-9_-]*`, so `_high_water` (starting with `_`) can never collide with a key.
//! Tables are separated by one blank line and every line ends with `\n`.
//!
//! ```toml
//! [items]
//! wooden_sword = 1
//! iron_sword = 2
//! _high_water = 4
//!
//! [npcs]
//! aeven_guard = 1
//! _high_water = 1
//! ```
//!
//! A table with no currently assigned keys keeps its section when its high water mark is
//! non-zero, so deleted ids stay reserved across loads and saves. The output is byte-stable:
//! the same lock always produces the same bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::keys::Key;

/// The reserved entry holding a table's high water mark in the lock file.
pub const HIGH_WATER_KEY: &str = "_high_water";

/// The `.gitattributes` line that routes `ids.lock.toml` through the merge driver.
pub const GITATTRIBUTES_LINE: &str = "ids.lock.toml merge=eostudio-ids";

/// The name of the git merge driver registered in `.gitattributes` and git config.
pub const MERGE_DRIVER_NAME: &str = "eostudio-ids";

/// The git config key holding the driver's display name.
pub const GIT_CONFIG_NAME_KEY: &str = "merge.eostudio-ids.name";

/// The value for [`GIT_CONFIG_NAME_KEY`].
pub const GIT_CONFIG_NAME_VALUE: &str = "EO Studio id lock merge driver";

/// The git config key holding the merge driver command.
pub const GIT_CONFIG_DRIVER_KEY: &str = "merge.eostudio-ids.driver";

/// The value for [`GIT_CONFIG_DRIVER_KEY`]. Git substitutes `%O`, `%A`, `%B`, `%L` and `%P`
/// (base, ours, theirs, marker size and path) before running the command.
pub const GIT_CONFIG_DRIVER_VALUE: &str = "eostudio-cli merge-ids %O %A %B %L %P";

/// The `.gitattributes` line to write into a project (D12).
pub fn gitattributes_line() -> &'static str {
    GITATTRIBUTES_LINE
}

/// The `(key, value)` pairs to set in git config for the merge driver.
pub fn git_config_entries() -> [(&'static str, &'static str); 2] {
    [
        (GIT_CONFIG_NAME_KEY, GIT_CONFIG_NAME_VALUE),
        (GIT_CONFIG_DRIVER_KEY, GIT_CONFIG_DRIVER_VALUE),
    ]
}

/// A git config snippet that registers the merge driver, for docs and `include`-style files.
pub fn git_config_snippet() -> String {
    format!(
        "[merge \"{MERGE_DRIVER_NAME}\"]\n\tname = {GIT_CONFIG_NAME_VALUE}\n\tdriver = {GIT_CONFIG_DRIVER_VALUE}\n"
    )
}

/// How an export assigns numeric ids to record keys (DESIGN.md §4.3).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IdPolicy {
    /// Keep locked ids; new keys take fresh ids and deleted ids stay reserved.
    #[default]
    Stable,
    /// Renumber every key densely in key order, removing gaps.
    Compact,
}

impl IdPolicy {
    /// Parse a target id-policy name (`stable` or `compact`).
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "stable" => Some(Self::Stable),
            "compact" => Some(Self::Compact),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Compact => "compact",
        }
    }
}

impl fmt::Display for IdPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Errors from loading, validating or building the id lock.
#[derive(Debug, Error)]
pub enum IdLockError {
    #[error("invalid ids.lock.toml: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("ids.lock.toml entry `{name}` is not a table")]
    NotATable { name: String },
    #[error("table `{table}` has an invalid key `{key}`: {source}")]
    InvalidKey {
        table: String,
        key: String,
        #[source]
        source: crate::keys::KeyError,
    },
    #[error("table `{table}` entry `{key}` is not an integer id")]
    ExpectedInteger { table: String, key: String },
    #[error("table `{table}` assigns id 0 to key `{key}`; ids start at 1")]
    ZeroId { table: String, key: Key },
    #[error("table `{table}` assigns invalid id {value} to key `{key}`")]
    InvalidId { table: String, key: Key, value: i64 },
    #[error("table `{table}` uses id {id} for both `{first}` and `{second}`")]
    DuplicateId {
        table: String,
        id: u32,
        first: Key,
        second: Key,
    },
    #[error("table `{table}` is missing `_high_water`")]
    MissingHighWater { table: String },
    #[error("table `{table}` has invalid `_high_water` value {value}")]
    InvalidHighWater { table: String, value: i64 },
    #[error(
        "table `{table}` has high water {high_water}, lower than its highest assigned id {max_id}"
    )]
    HighWaterTooLow {
        table: String,
        high_water: u32,
        max_id: u32,
    },
}

/// One table's key/id mapping and high water mark.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableLock {
    by_key: BTreeMap<Key, u32>,
    by_id: BTreeMap<u32, Key>,
    high_water: u32,
}

impl TableLock {
    /// The highest id ever assigned in this table.
    pub fn high_water(&self) -> u32 {
        self.high_water
    }

    /// Number of keys currently mapped.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Whether the table currently maps no keys.
    pub fn is_empty(&self) -> bool {
        self.by_key.is_empty()
    }

    /// The id locked to `key`, if any.
    pub fn id_of(&self, key: &Key) -> Option<u32> {
        self.by_key.get(key).copied()
    }

    /// The key locked to `id`, if any.
    pub fn key_of(&self, id: u32) -> Option<&Key> {
        self.by_id.get(&id)
    }

    /// Iterate `(key, id)` pairs sorted by key.
    pub fn iter(&self) -> impl Iterator<Item = (&Key, u32)> {
        self.by_key.iter().map(|(key, &id)| (key, id))
    }

    /// Iterate `(id, key)` pairs sorted by id.
    pub fn iter_by_id(&self) -> impl Iterator<Item = (u32, &Key)> {
        self.by_id.iter().map(|(&id, key)| (id, key))
    }

    fn insert_checked(&mut self, table: &str, key: Key, id: u32) -> Result<(), IdLockError> {
        if id == 0 {
            return Err(IdLockError::ZeroId {
                table: table.to_owned(),
                key,
            });
        }
        if let Some(first) = self.by_id.get(&id) {
            return Err(IdLockError::DuplicateId {
                table: table.to_owned(),
                id,
                first: first.clone(),
                second: key,
            });
        }
        self.by_key.insert(key.clone(), id);
        self.by_id.insert(id, key);
        Ok(())
    }
}

/// The result of [`IdLock::assign`] for one table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Assignment {
    ids: BTreeMap<Key, u32>,
    /// Dense export slots: `export[id - 1]` is the key for id `id`, or `None` for a gap.
    /// Its length is the highest id currently mapped in the table (not the high water mark).
    export: Vec<Option<Key>>,
}

impl Assignment {
    /// The final key → id mapping in the table.
    pub fn ids(&self) -> &BTreeMap<Key, u32> {
        &self.ids
    }

    /// The id assigned to `key`, if it is in this assignment.
    pub fn id_of(&self, key: &Key) -> Option<u32> {
        self.ids.get(key).copied()
    }

    /// Dense export slots: index `id - 1` holds the key for `id`, or `None` for a blank
    /// placeholder record.
    pub fn export(&self) -> &[Option<Key>] {
        &self.export
    }

    /// Consume the assignment and return the dense export slots.
    pub fn into_export(self) -> Vec<Option<Key>> {
        self.export
    }

    /// Highest id currently mapped (0 when the table is empty).
    pub fn max_id(&self) -> u32 {
        self.export.len() as u32
    }
}

/// The committed key → id lock for every table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdLock {
    tables: BTreeMap<String, TableLock>,
}

impl IdLock {
    /// Create an empty lock.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the lock has no tables.
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// The table names in sorted order.
    pub fn table_names(&self) -> impl Iterator<Item = &str> {
        self.tables.keys().map(String::as_str)
    }

    /// All tables sorted by name.
    pub fn tables(&self) -> impl Iterator<Item = (&str, &TableLock)> {
        self.tables
            .iter()
            .map(|(name, table)| (name.as_str(), table))
    }

    /// Look up a table by name.
    pub fn table(&self, name: &str) -> Option<&TableLock> {
        self.tables.get(name)
    }

    /// Removes and returns one table's lock (used when a record type is
    /// deleted; undo restores the returned table unchanged).
    pub fn remove_table(&mut self, table: &str) -> Option<TableLock> {
        self.tables.remove(table)
    }

    /// Puts a removed table lock back unchanged.
    pub fn restore_table(&mut self, table: &str, lock: TableLock) {
        self.tables.insert(table.to_owned(), lock);
    }

    fn assign_table(&mut self, table: &str, keys_in_order: &[Key]) -> Option<TableLock> {
        if keys_in_order.is_empty() && !self.tables.contains_key(table) {
            return None;
        }

        let existing = self.tables.remove(table).unwrap_or_default();
        let old_high_water = existing.high_water;
        let mut high_water = old_high_water;
        let mut by_key = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        let mut seen = BTreeSet::new();

        for key in keys_in_order {
            if !seen.insert(key.clone()) {
                continue;
            }
            let id = match existing.by_key.get(key) {
                Some(&id) => id,
                None => {
                    let Some(next) = high_water.checked_add(1) else {
                        panic!("id space exhausted for table `{table}`");
                    };
                    high_water = next;
                    next
                }
            };
            by_key.insert(key.clone(), id);
            by_id.insert(id, key.clone());
        }

        let locked = TableLock {
            by_key,
            by_id,
            high_water,
        };
        self.tables.insert(table.to_owned(), locked.clone());
        Some(locked)
    }

    /// Assign ids for `table` under the `stable` policy.
    ///
    /// Keys already in the lock keep their id. New keys receive `high_water + 1`,
    /// `high_water + 2`, ... in the order given. Keys no longer present are removed from the
    /// mapping, but `high_water` is preserved so their ids are never reused.
    pub fn assign(&mut self, table: &str, keys_in_order: &[Key]) -> Assignment {
        let Some(locked) = self.assign_table(table, keys_in_order) else {
            return Assignment::default();
        };
        let mut export = Vec::with_capacity(locked.by_id.len());
        if let Some(&max_id) = locked.by_id.keys().next_back() {
            export.resize(max_id as usize, None);
            for (&id, key) in &locked.by_id {
                export[(id - 1) as usize] = Some(key.clone());
            }
        }
        Assignment {
            ids: locked.by_key,
            export,
        }
    }

    /// Assign ids exactly as [`Self::assign`] does without building the dense
    /// export slot vector. Exporters check the format limit and walk the sparse
    /// lock themselves, so a huge gap cannot allocate gigabytes here first.
    pub fn assign_in_place(&mut self, table: &str, keys_in_order: &[Key]) {
        let _ = self.assign_table(table, keys_in_order);
    }

    /// Assign ids for `table` under `policy` (DESIGN.md §4.3).
    ///
    /// `Stable` is [`Self::assign`]'s current behaviour. `Compact` renumbers
    /// every present key densely (`1..=n`) in ascending key order and sets the
    /// high water mark to `n`, so the lock records the dense mapping.
    pub fn assign_with_policy(
        &mut self,
        table: &str,
        keys_in_order: &[Key],
        policy: IdPolicy,
    ) -> Assignment {
        match policy {
            IdPolicy::Stable => self.assign(table, keys_in_order),
            IdPolicy::Compact => self.assign_compact(table, keys_in_order),
        }
    }

    fn assign_compact(&mut self, table: &str, keys_in_order: &[Key]) -> Assignment {
        if keys_in_order.is_empty() && !self.tables.contains_key(table) {
            return Assignment::default();
        }
        let existing_high_water = self
            .tables
            .remove(table)
            .map(|existing| existing.high_water)
            .unwrap_or(0);
        let ordered: BTreeSet<Key> = keys_in_order.iter().cloned().collect();
        if ordered.is_empty() {
            if existing_high_water > 0 {
                self.tables.insert(
                    table.to_owned(),
                    TableLock {
                        by_key: BTreeMap::new(),
                        by_id: BTreeMap::new(),
                        high_water: 0,
                    },
                );
            }
            return Assignment::default();
        }
        let mut by_key = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        let mut export = Vec::with_capacity(ordered.len());
        for (index, key) in ordered.into_iter().enumerate() {
            let id = (index as u32) + 1;
            by_key.insert(key.clone(), id);
            by_id.insert(id, key.clone());
            export.push(Some(key));
        }
        let high_water = export.len() as u32;
        let ids = by_key.clone();
        self.tables.insert(
            table.to_owned(),
            TableLock {
                by_key,
                by_id,
                high_water,
            },
        );
        Assignment { ids, export }
    }

    /// Merges the lock changes a background build made (`base` -> `built`)
    /// back onto this live lock without dropping edits made while it ran.
    ///
    /// `contains` reports whether a key still exists in the live project for
    /// that table (so keys deleted during the build are not resurrected, and a
    /// key renamed during the build receives the build's new id under its new
    /// name). Ids assigned or changed by the build are applied to the matching
    /// live keys; all other live mappings are preserved. Duplicate ids keep the
    /// build-changed key and give the other a fresh id above the high water
    /// mark. Returns whether the live lock changed.
    pub(crate) fn merge_build(
        &mut self,
        base: &IdLock,
        built: &IdLock,
        contains: &dyn Fn(&str, &Key) -> bool,
    ) -> bool {
        let mut result = self.clone();
        let mut any_changed = false;
        for (table_name, built_table) in &built.tables {
            let base_table = base.tables.get(table_name);
            let live_table = self.tables.get(table_name).cloned().unwrap_or_default();
            let base_changed = match base_table {
                Some(base_table) => {
                    base_table.by_key != built_table.by_key
                        || base_table.high_water != built_table.high_water
                }
                None => !built_table.by_key.is_empty() || built_table.high_water != 0,
            };
            if !base_changed {
                continue;
            }
            let base_by_key = base_table.map(|table| &table.by_key);
            let mut desired = live_table.by_key.clone();
            desired.retain(|key, _| contains(table_name, key));
            let mut touched: BTreeSet<Key> = BTreeSet::new();
            for (key, &built_id) in &built_table.by_key {
                let base_id = base_by_key.and_then(|map| map.get(key).copied());
                if base_id == Some(built_id) {
                    continue;
                }
                let target = if contains(table_name, key) {
                    Some(key.clone())
                } else if let Some(old_id) = base_id {
                    live_table
                        .by_id
                        .get(&old_id)
                        .filter(|renamed| {
                            !base_by_key.is_some_and(|map| map.contains_key(*renamed))
                                && !built_table.by_key.contains_key(*renamed)
                                && contains(table_name, renamed)
                        })
                        .cloned()
                } else {
                    None
                };
                if let Some(target) = target {
                    desired.insert(target.clone(), built_id);
                    touched.insert(target);
                }
            }
            let mut groups: BTreeMap<u32, Vec<Key>> = BTreeMap::new();
            for (key, id) in &desired {
                groups.entry(*id).or_default().push(key.clone());
            }
            let mut high_water = built_table
                .high_water
                .max(desired.values().copied().max().unwrap_or(0));
            let mut final_map: BTreeMap<Key, u32> = BTreeMap::new();
            let mut fresh: Vec<Key> = Vec::new();
            for (id, mut keys) in groups {
                keys.sort_by(|left, right| {
                    let rank = |key: &Key| {
                        (
                            !touched.contains(key),
                            base_by_key.is_some_and(|map| !map.contains_key(key)),
                            key.clone(),
                        )
                    };
                    rank(left).cmp(&rank(right))
                });
                let winner = keys.remove(0);
                final_map.insert(winner, id);
                fresh.extend(keys);
            }
            for key in fresh {
                high_water = high_water.checked_add(1).unwrap_or(high_water);
                while final_map.values().any(|id| *id == high_water) {
                    high_water = high_water.checked_add(1).unwrap_or(high_water);
                }
                final_map.insert(key, high_water);
            }
            if let Some(&max_id) = final_map.values().max() {
                high_water = high_water.max(max_id);
            }
            let mut by_key = BTreeMap::new();
            let mut by_id = BTreeMap::new();
            for (key, id) in final_map {
                by_id.insert(id, key.clone());
                by_key.insert(key, id);
            }
            let merged = TableLock {
                by_key,
                by_id,
                high_water,
            };
            if merged != live_table {
                result.tables.insert(table_name.clone(), merged);
                any_changed = true;
            }
        }
        if any_changed {
            *self = result;
        }
        any_changed
    }

    /// Removes the reserved `id` from `key` when it still holds that exact
    /// number. The high water mark is lowered to `id - 1` only when nothing was
    /// numbered since (the table's high water mark is still `id`); otherwise
    /// later numbers are kept. Returns whether the key was released.
    pub(crate) fn release_reserved_id(&mut self, table: &str, key: &Key, id: u32) -> bool {
        let Some(entry) = self.tables.get_mut(table) else {
            return false;
        };
        if entry.by_key.get(key) != Some(&id) {
            return false;
        }
        entry.by_key.remove(key);
        entry.by_id.remove(&id);
        if entry.high_water == id {
            entry.high_water = id.saturating_sub(1);
        }
        if entry.by_key.is_empty() && entry.high_water == 0 {
            self.tables.remove(table);
        }
        true
    }

    /// Moves the locked id from `old` to `new` in `table`, keeping the id and
    /// high water mark. Returns whether an entry was renamed (false when `old`
    /// had no id or `new` already has one).
    pub fn rename(&mut self, table: &str, old: &Key, new: &Key) -> bool {
        if old == new {
            return false;
        }
        let Some(entry) = self.tables.get_mut(table) else {
            return false;
        };
        if entry.by_key.contains_key(new) {
            return false;
        }
        let Some(id) = entry.by_key.remove(old) else {
            return false;
        };
        entry.by_id.remove(&id);
        entry.by_key.insert(new.clone(), id);
        entry.by_id.insert(id, new.clone());
        true
    }

    /// Removes one key from a table without lowering its high water mark, so
    /// the removed id is never reused. Returns whether the key was present.
    pub fn remove(&mut self, table: &str, key: &Key) -> bool {
        let Some(entry) = self.tables.get_mut(table) else {
            return false;
        };
        let Some(id) = entry.by_key.remove(key) else {
            return false;
        };
        entry.by_id.remove(&id);
        true
    }

    /// Inserts an explicit `key -> id` pair for `table` if the key is not
    /// already present, keeping the table's high water mark at least `id`.
    ///
    /// Used when importing a source format whose numeric ids must be kept.
    /// An existing key keeps its locked id; an id already claimed by a
    /// different key is rejected as [`IdLockError::DuplicateId`].
    pub fn insert_if_missing(&mut self, table: &str, key: Key, id: u32) -> Result<(), IdLockError> {
        if id == 0 {
            return Err(IdLockError::ZeroId {
                table: table.to_owned(),
                key,
            });
        }
        let entry = self.tables.entry(table.to_owned()).or_default();
        if entry.by_key.contains_key(&key) {
            return Ok(());
        }
        if let Some(first) = entry.by_id.get(&id) {
            return Err(IdLockError::DuplicateId {
                table: table.to_owned(),
                id,
                first: first.clone(),
                second: key,
            });
        }
        entry.by_key.insert(key.clone(), id);
        entry.by_id.insert(id, key);
        if id > entry.high_water {
            entry.high_water = id;
        }
        Ok(())
    }

    /// Serialise the lock in the canonical TOML format documented at the module level.
    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        for (index, (name, table)) in self.tables.iter().enumerate() {
            if index > 0 {
                out.push('\n');
            }
            out.push('[');
            out.push_str(&toml_key(name));
            out.push_str("]\n");
            for (id, key) in table.iter_by_id() {
                out.push_str(key.as_str());
                out.push_str(" = ");
                out.push_str(&id.to_string());
                out.push('\n');
            }
            out.push_str(HIGH_WATER_KEY);
            out.push_str(" = ");
            out.push_str(&table.high_water.to_string());
            out.push('\n');
        }
        out
    }

    /// Parse and validate a lock in the canonical TOML format.
    pub fn from_toml(text: &str) -> Result<Self, IdLockError> {
        let document: toml::Table = toml::from_str(text)?;
        let mut lock = Self::new();

        for (table_name, value) in document {
            let toml::Value::Table(entries) = value else {
                return Err(IdLockError::NotATable { name: table_name });
            };

            let mut table = TableLock::default();
            let mut high_water: Option<u32> = None;

            for (entry_name, entry_value) in entries {
                if entry_name == HIGH_WATER_KEY {
                    let Some(value) = entry_value.as_integer() else {
                        return Err(IdLockError::ExpectedInteger {
                            table: table_name,
                            key: entry_name,
                        });
                    };
                    let value =
                        u32::try_from(value).map_err(|_| IdLockError::InvalidHighWater {
                            table: table_name.clone(),
                            value,
                        })?;
                    high_water = Some(value);
                    continue;
                }

                let key = Key::from_str(&entry_name).map_err(|source| IdLockError::InvalidKey {
                    table: table_name.clone(),
                    key: entry_name.clone(),
                    source,
                })?;
                let Some(raw) = entry_value.as_integer() else {
                    return Err(IdLockError::ExpectedInteger {
                        table: table_name,
                        key: entry_name,
                    });
                };
                if raw == 0 {
                    return Err(IdLockError::ZeroId {
                        table: table_name,
                        key,
                    });
                }
                if raw < 0 {
                    return Err(IdLockError::InvalidId {
                        table: table_name,
                        key,
                        value: raw,
                    });
                }
                let id = u32::try_from(raw).map_err(|_| IdLockError::InvalidId {
                    table: table_name.clone(),
                    key: key.clone(),
                    value: raw,
                })?;
                table.insert_checked(&table_name, key, id)?;
            }

            let Some(high_water) = high_water else {
                return Err(IdLockError::MissingHighWater { table: table_name });
            };
            let max_id = table.by_id.keys().next_back().copied().unwrap_or(0);
            if high_water < max_id {
                return Err(IdLockError::HighWaterTooLow {
                    table: table_name,
                    high_water,
                    max_id,
                });
            }
            table.high_water = high_water;
            lock.tables.insert(table_name, table);
        }

        Ok(lock)
    }
}

impl fmt::Display for IdLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_toml())
    }
}

impl FromStr for IdLock {
    type Err = IdLockError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_toml(s)
    }
}

/// A canonical old -> new numeric id map per table, produced when an export
/// changes the ids of keys present in the previous lock (DESIGN.md §4.3).
///
/// Only changed mappings are stored; keys whose id did not change are omitted.
/// The JSON form is also the input to `eostudio-cli migrate-db`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdMapping {
    #[serde(default = "default_mapping_version")]
    pub version: u32,
    #[serde(default)]
    pub tables: BTreeMap<String, BTreeMap<u32, u32>>,
}

fn default_mapping_version() -> u32 {
    1
}

impl Default for IdMapping {
    fn default() -> Self {
        Self {
            version: 1,
            tables: BTreeMap::new(),
        }
    }
}

impl IdMapping {
    /// Compare the previous lock with the new lock and collect every key whose
    /// id changed, keyed by old id -> new id per table.
    pub fn between(previous: &IdLock, current: &IdLock) -> Self {
        let mut mapping = Self::default();
        for (table, current_lock) in current.tables() {
            let Some(previous_lock) = previous.table(table) else {
                continue;
            };
            let mut changes = BTreeMap::new();
            for (key, new_id) in current_lock.iter() {
                if let Some(old_id) = previous_lock.id_of(key)
                    && old_id != new_id
                {
                    changes.insert(old_id, new_id);
                }
            }
            if !changes.is_empty() {
                mapping.tables.insert(table.to_owned(), changes);
            }
        }
        mapping
    }

    /// Whether no id changed.
    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }

    /// The changed id map for one table.
    pub fn table(&self, name: &str) -> Option<&BTreeMap<u32, u32>> {
        self.tables.get(name)
    }

    /// Number of changed ids across every table.
    pub fn changed_count(&self) -> usize {
        self.tables.values().map(BTreeMap::len).sum()
    }
}

/// Format a TOML table name, quoting it if it is not a bare key.
fn toml_key(name: &str) -> String {
    let bare = !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-');
    if bare {
        return name.to_owned();
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for ch in name.chars() {
        match ch {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            ch if ch.is_control() => {
                quoted.push_str(&format!("\\u{:04X}", ch as u32));
            }
            ch => quoted.push(ch),
        }
    }
    quoted.push('"');
    quoted
}

/// What one merge changed or had to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeNote {
    /// A key existed on both sides with different ids.
    KeyIdConflict {
        table: String,
        key: Key,
        base: Option<u32>,
        ours: u32,
        theirs: u32,
        kept: u32,
    },
    /// Two different keys claimed the same id; the loser got a fresh id.
    IdCollision {
        table: String,
        id: u32,
        winner: Key,
        loser: Key,
        fresh: u32,
    },
}

impl fmt::Display for MergeNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MergeNote::KeyIdConflict {
                table,
                key,
                base,
                ours,
                theirs,
                kept,
            } => {
                write!(
                    f,
                    "{table}: key `{key}` has ours={ours}, theirs={theirs}, base={base:?}; kept {kept}"
                )
            }
            MergeNote::IdCollision {
                table,
                id,
                winner,
                loser,
                fresh,
            } => write!(
                f,
                "{table}: id {id} claimed by `{winner}` and `{loser}`; `{winner}` kept it, `{loser}` gets {fresh}"
            ),
        }
    }
}

/// The result of repairing a conflicted `ids.lock.toml` (DESIGN.md §4.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockRepair {
    pub lock: IdLock,
    /// Choices the merge had to make, for the Output pane.
    pub notes: Vec<MergeNote>,
}

fn is_conflict_marker(line: &str, marker: char) -> bool {
    let line = line.trim_end_matches(['\r', '\n']);
    let count = line.chars().take_while(|ch| *ch == marker).count();
    if count < 7 {
        return false;
    }
    let rest = &line[count..];
    rest.is_empty() || rest.starts_with(' ')
}

/// Whether `text` still contains git conflict markers.
pub fn has_conflict_markers(text: &str) -> bool {
    let mut start = false;
    let mut end = false;
    for line in text.lines() {
        if is_conflict_marker(line, '<') {
            start = true;
        } else if is_conflict_marker(line, '>') {
            end = true;
        }
    }
    start && end
}

/// Split a conflicted file into its ours, base and theirs sides. Context lines outside a
/// conflict belong to every side. Two-way conflicts have no `|||||||` section, so their base
/// consists only of the common context.
fn split_conflict_sides(text: &str) -> (String, String, String) {
    enum State {
        Normal,
        Ours,
        Base,
        Theirs,
    }
    let mut state = State::Normal;
    let mut ours = String::new();
    let mut base = String::new();
    let mut theirs = String::new();
    for line in text.split_inclusive('\n') {
        if is_conflict_marker(line, '<') {
            state = State::Ours;
        } else if is_conflict_marker(line, '|') {
            state = State::Base;
        } else if is_conflict_marker(line, '=') {
            state = State::Theirs;
        } else if is_conflict_marker(line, '>') {
            state = State::Normal;
        } else {
            match state {
                State::Normal => {
                    ours.push_str(line);
                    base.push_str(line);
                    theirs.push_str(line);
                }
                State::Ours => ours.push_str(line),
                State::Base => base.push_str(line),
                State::Theirs => theirs.push_str(line),
            }
        }
    }
    (ours, base, theirs)
}

/// Repair a conflicted `ids.lock.toml` using the same union merge as the git merge driver
/// (DESIGN.md §4.3): both sides are merged, a base key keeps a contested id and the other
/// claimant gets a fresh id. A file without conflict markers parses as an unchanged lock.
pub fn repair_conflicted_lock(text: &str) -> Result<LockRepair, IdLockError> {
    let (ours_text, base_text, theirs_text) = split_conflict_sides(text);
    let ours = IdLock::from_toml(&ours_text)?;
    let base = IdLock::from_toml(&base_text)?;
    let theirs = IdLock::from_toml(&theirs_text)?;
    let (lock, notes) = merge(&base, &ours, &theirs);
    Ok(LockRepair { lock, notes })
}

/// Three-way merge of id locks for the git merge driver (DESIGN.md §4.3).
///
/// The result takes the union of ours and theirs per table. Same key with the same id on both
/// sides stays; a key with different ids keeps the base id when base has the key, otherwise
/// ours. When different keys claim the same id, a key present in base keeps it, otherwise a key
/// present in ours keeps it; every other claimant gets a fresh id above the maximum high water
/// mark of all three locks, in sorted table/key order. High water is the maximum of all three,
/// bumped by fresh assignments.
pub fn merge(base: &IdLock, ours: &IdLock, theirs: &IdLock) -> (IdLock, Vec<MergeNote>) {
    let empty = TableLock::default();
    let mut table_names = BTreeSet::new();
    table_names.extend(base.tables.keys().cloned());
    table_names.extend(ours.tables.keys().cloned());
    table_names.extend(theirs.tables.keys().cloned());

    let mut merged = IdLock::new();
    let mut notes = Vec::new();

    for table_name in table_names {
        let base_table = base.tables.get(&table_name).unwrap_or(&empty);
        let ours_table = ours.tables.get(&table_name).unwrap_or(&empty);
        let theirs_table = theirs.tables.get(&table_name).unwrap_or(&empty);

        let mut keys = BTreeSet::new();
        keys.extend(ours_table.by_key.keys().cloned());
        keys.extend(theirs_table.by_key.keys().cloned());

        let mut proposed = BTreeMap::new();
        for key in keys {
            let ours_id = ours_table.by_key.get(&key).copied();
            let theirs_id = theirs_table.by_key.get(&key).copied();
            let base_id = base_table.by_key.get(&key).copied();

            let id = match (ours_id, theirs_id) {
                (Some(ours_id), Some(theirs_id)) if ours_id == theirs_id => ours_id,
                (Some(ours_id), Some(theirs_id)) => {
                    let kept = base_id.unwrap_or(ours_id);
                    notes.push(MergeNote::KeyIdConflict {
                        table: table_name.clone(),
                        key: key.clone(),
                        base: base_id,
                        ours: ours_id,
                        theirs: theirs_id,
                        kept,
                    });
                    kept
                }
                (Some(ours_id), None) => ours_id,
                (None, Some(theirs_id)) => theirs_id,
                (None, None) => continue,
            };
            proposed.insert(key, id);
        }

        let mut claims: BTreeMap<u32, Vec<Key>> = BTreeMap::new();
        for (key, id) in &proposed {
            claims.entry(*id).or_default().push(key.clone());
        }

        let mut high_water = base_table
            .high_water
            .max(ours_table.high_water)
            .max(theirs_table.high_water);
        if let Some(&max_proposed) = proposed.values().max() {
            high_water = high_water.max(max_proposed);
        }

        let mut final_by_key = BTreeMap::new();
        for (id, claimants) in claims {
            if claimants.len() == 1 {
                final_by_key.insert(claimants[0].clone(), id);
                continue;
            }

            let mut winner_index = 0;
            for index in 1..claimants.len() {
                let rank = |key: &Key| {
                    if base_table.by_key.contains_key(key) {
                        0u8
                    } else if ours_table.by_key.contains_key(key) {
                        1u8
                    } else {
                        2u8
                    }
                };
                let candidate = &claimants[index];
                let current = &claimants[winner_index];
                let candidate_rank = rank(candidate);
                let current_rank = rank(current);
                if candidate_rank < current_rank
                    || (candidate_rank == current_rank && candidate < current)
                {
                    winner_index = index;
                }
            }

            let winner = claimants[winner_index].clone();
            for (index, key) in claimants.into_iter().enumerate() {
                if index == winner_index {
                    final_by_key.insert(key, id);
                } else {
                    let Some(next) = high_water.checked_add(1) else {
                        panic!("id space exhausted for table `{table_name}`");
                    };
                    high_water = next;
                    notes.push(MergeNote::IdCollision {
                        table: table_name.clone(),
                        id,
                        winner: winner.clone(),
                        loser: key.clone(),
                        fresh: next,
                    });
                    final_by_key.insert(key, next);
                }
            }
        }

        let mut by_id = BTreeMap::new();
        for (key, id) in &final_by_key {
            by_id.insert(*id, key.clone());
        }
        merged.tables.insert(
            table_name,
            TableLock {
                by_key: final_by_key,
                by_id,
                high_water,
            },
        );
    }

    (merged, notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(s: &str) -> Key {
        s.parse().unwrap()
    }

    #[test]
    fn git_helpers_describe_the_driver() {
        assert_eq!(gitattributes_line(), "ids.lock.toml merge=eostudio-ids");
        assert_eq!(
            git_config_entries(),
            [
                ("merge.eostudio-ids.name", "EO Studio id lock merge driver"),
                (
                    "merge.eostudio-ids.driver",
                    "eostudio-cli merge-ids %O %A %B %L %P"
                ),
            ]
        );
        let snippet = git_config_snippet();
        assert!(snippet.contains("[merge \"eostudio-ids\"]"));
        assert!(snippet.contains("name = EO Studio id lock merge driver"));
        assert!(snippet.contains("driver = eostudio-cli merge-ids %O %A %B %L %P"));
    }

    fn lock(text: &str) -> IdLock {
        IdLock::from_toml(text).unwrap()
    }

    #[test]
    fn toml_canonical_format_and_roundtrip() {
        let mut lock = IdLock::new();
        let sword = key("wooden_sword");
        let iron = key("iron_sword");
        lock.assign("items", &[sword.clone(), iron.clone()]);
        let guard = key("aeven_guard");
        lock.assign("npcs", std::slice::from_ref(&guard));

        let expected = "\
[items]
wooden_sword = 1
iron_sword = 2
_high_water = 2

[npcs]
aeven_guard = 1
_high_water = 1
";
        let text = lock.to_toml();
        assert_eq!(text, expected);
        assert_eq!(lock.to_string(), expected);

        let parsed = IdLock::from_toml(&text).unwrap();
        assert_eq!(parsed, lock);
        assert_eq!(parsed.to_toml(), text);
        assert_eq!(parsed.to_toml(), parsed.to_toml());
        assert_eq!(text.parse::<IdLock>().unwrap(), lock);
    }

    #[test]
    fn toml_sorted_by_table_and_id_not_key() {
        let text = "\
[zebras]
zebra = 2
antelope = 1
_high_water = 2

[animals]
lion = 10
_high_water = 10
";
        let parsed = lock(text);
        assert_eq!(
            parsed.to_toml(),
            "\
[animals]
lion = 10
_high_water = 10

[zebras]
antelope = 1
zebra = 2
_high_water = 2
"
        );
    }

    #[test]
    fn assign_new_and_kept() {
        let mut lock = IdLock::new();
        let a = key("a");
        let b = key("b");
        let c = key("c");

        let first = lock.assign("items", &[a.clone(), b.clone()]);
        assert_eq!(first.id_of(&a), Some(1));
        assert_eq!(first.id_of(&b), Some(2));
        assert_eq!(first.export(), &[Some(a.clone()), Some(b.clone())]);

        let second = lock.assign("items", &[b.clone(), c.clone()]);
        assert_eq!(second.id_of(&a), None);
        assert_eq!(second.id_of(&b), Some(2));
        assert_eq!(second.id_of(&c), Some(3));
        assert_eq!(second.export(), &[None, Some(b.clone()), Some(c.clone())]);
        assert_eq!(lock.table("items").unwrap().high_water(), 3);
    }

    #[test]
    fn deleted_ids_are_not_reused() {
        let mut lock = IdLock::new();
        let a = key("a");
        let b = key("b");
        let c = key("c");

        lock.assign("items", &[a.clone(), b.clone()]);
        let after_delete = lock.assign("items", std::slice::from_ref(&a));
        assert_eq!(after_delete.export(), &[Some(a.clone())]);
        assert_eq!(lock.table("items").unwrap().high_water(), 2);

        let after_add = lock.assign("items", &[a.clone(), c.clone()]);
        assert_eq!(after_add.id_of(&c), Some(3));
        assert_eq!(after_add.export(), &[Some(a), None, Some(c)]);
        assert_eq!(lock.table("items").unwrap().high_water(), 3);
    }

    #[test]
    fn deleting_all_keys_keeps_high_water_in_file() {
        let mut lock = IdLock::new();
        let a = key("a");
        lock.assign("items", &[a]);
        let empty = lock.assign("items", &[]);
        assert!(empty.export().is_empty());
        assert_eq!(lock.table("items").unwrap().len(), 0);
        assert_eq!(lock.table("items").unwrap().high_water(), 1);

        let text = lock.to_toml();
        assert_eq!(text, "[items]\n_high_water = 1\n");
        let reloaded = IdLock::from_toml(&text).unwrap();
        assert_eq!(reloaded, lock);

        let mut reloaded = reloaded;
        let b = key("b");
        let assigned = reloaded.assign("items", std::slice::from_ref(&b));
        assert_eq!(assigned.id_of(&b), Some(2));
    }

    #[test]
    fn assign_duplicate_input_keeps_one_id() {
        let mut lock = IdLock::new();
        let a = key("a");
        let b = key("b");
        let result = lock.assign("items", &[a.clone(), b.clone(), a.clone()]);
        assert_eq!(result.id_of(&a), Some(1));
        assert_eq!(result.id_of(&b), Some(2));
        assert_eq!(result.export().len(), 2);
        assert_eq!(lock.table("items").unwrap().high_water(), 2);
    }

    #[test]
    fn assign_does_not_create_empty_table() {
        let mut lock = IdLock::new();
        let assignment = lock.assign("items", &[]);
        assert!(assignment.export().is_empty());
        assert!(lock.table("items").is_none());
        assert!(lock.is_empty());
    }

    #[test]
    fn insert_if_missing_keeps_ids_and_high_water() {
        let mut lock = IdLock::new();
        let a = key("a");
        let b = key("b");
        lock.insert_if_missing("items", a.clone(), 5).unwrap();
        assert_eq!(lock.table("items").unwrap().id_of(&a), Some(5));
        assert_eq!(lock.table("items").unwrap().high_water(), 5);

        // Same key again is a no-op and keeps its id.
        lock.insert_if_missing("items", a.clone(), 9).unwrap();
        assert_eq!(lock.table("items").unwrap().id_of(&a), Some(5));
        assert_eq!(lock.table("items").unwrap().high_water(), 5);

        // Lower explicit id does not lower the high water mark.
        lock.insert_if_missing("items", b.clone(), 2).unwrap();
        assert_eq!(lock.table("items").unwrap().id_of(&b), Some(2));
        assert_eq!(lock.table("items").unwrap().high_water(), 5);

        // Duplicate id for a different key is an error.
        let c = key("c");
        assert!(matches!(
            lock.insert_if_missing("items", c, 5).unwrap_err(),
            IdLockError::DuplicateId { id: 5, .. }
        ));
        // Id 0 is rejected.
        assert!(matches!(
            lock.insert_if_missing("items", key("d"), 0).unwrap_err(),
            IdLockError::ZeroId { .. }
        ));
    }

    #[test]
    fn rename_moves_id_and_keeps_high_water() {
        let mut lock = IdLock::new();
        let a = key("a");
        let b = key("b");
        let renamed = key("renamed");
        lock.assign("items", &[a.clone(), b.clone()]);
        assert!(lock.rename("items", &a, &renamed));
        assert_eq!(lock.table("items").unwrap().id_of(&renamed), Some(1));
        assert_eq!(lock.table("items").unwrap().id_of(&a), None);
        assert_eq!(lock.table("items").unwrap().high_water(), 2);
        assert!(!lock.rename("items", &a, &renamed));
        assert!(!lock.rename("items", &renamed, &b));
        assert_eq!(lock.table("items").unwrap().id_of(&renamed), Some(1));
    }

    #[test]
    fn remove_drops_key_and_keeps_high_water() {
        let mut lock = IdLock::new();
        let a = key("a");
        let b = key("b");
        lock.assign("items", &[a.clone(), b.clone()]);
        assert!(lock.remove("items", &a));
        assert!(!lock.remove("items", &a));
        let table = lock.table("items").unwrap();
        assert_eq!(table.id_of(&a), None);
        assert_eq!(table.key_of(1), None);
        assert_eq!(table.id_of(&b), Some(2));
        assert_eq!(table.high_water(), 2);
    }

    #[test]
    fn validation_rejects_zero_id() {
        let error = IdLock::from_toml("[items]\nfoo = 0\n_high_water = 1\n").unwrap_err();
        assert!(matches!(error, IdLockError::ZeroId { .. }));
    }

    #[test]
    fn validation_rejects_duplicate_id() {
        let error = IdLock::from_toml("[items]\na = 1\nb = 1\n_high_water = 1\n").unwrap_err();
        match error {
            IdLockError::DuplicateId {
                table,
                id,
                first,
                second,
            } => {
                assert_eq!(table, "items");
                assert_eq!(id, 1);
                assert_eq!(first.as_str(), "a");
                assert_eq!(second.as_str(), "b");
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn validation_rejects_high_water_too_low() {
        let error = IdLock::from_toml("[items]\na = 3\n_high_water = 2\n").unwrap_err();
        match error {
            IdLockError::HighWaterTooLow {
                table,
                high_water,
                max_id,
            } => {
                assert_eq!(table, "items");
                assert_eq!(high_water, 2);
                assert_eq!(max_id, 3);
            }
            other => panic!("unexpected error: {other}"),
        }
    }

    #[test]
    fn validation_rejects_missing_high_water_and_bad_values() {
        assert!(matches!(
            IdLock::from_toml("[items]\na = 1\n").unwrap_err(),
            IdLockError::MissingHighWater { .. }
        ));
        assert!(matches!(
            IdLock::from_toml("[items]\nBad = 1\n_high_water = 1\n").unwrap_err(),
            IdLockError::InvalidKey { .. }
        ));
        assert!(matches!(
            IdLock::from_toml("[items]\na = \"one\"\n_high_water = 1\n").unwrap_err(),
            IdLockError::ExpectedInteger { .. }
        ));
        assert!(matches!(
            IdLock::from_toml("[items]\na = -1\n_high_water = 1\n").unwrap_err(),
            IdLockError::InvalidId { .. }
        ));
        assert!(matches!(
            IdLock::from_toml("[items]\na = 1\n_high_water = -1\n").unwrap_err(),
            IdLockError::InvalidHighWater { .. }
        ));
        assert!(matches!(
            IdLock::from_toml("[items\n").unwrap_err(),
            IdLockError::Toml(_)
        ));
        assert!(matches!(
            IdLock::from_toml("value = 1\n").unwrap_err(),
            IdLockError::NotATable { .. }
        ));
    }

    #[test]
    fn merge_unions_and_keeps_same_ids() {
        let base = lock("[items]\na = 1\n_high_water = 1\n");
        let ours = lock("[items]\na = 1\nb = 2\n_high_water = 2\n");
        let theirs = lock("[items]\na = 1\nc = 3\n_high_water = 3\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        assert!(notes.is_empty());
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(1));
        assert_eq!(table.id_of(&key("b")), Some(2));
        assert_eq!(table.id_of(&key("c")), Some(3));
        assert_eq!(table.high_water(), 3);
    }

    #[test]
    fn merge_key_with_different_ids_uses_base() {
        let base = lock("[items]\na = 1\n_high_water = 1\n");
        let ours = lock("[items]\na = 2\n_high_water = 2\n");
        let theirs = lock("[items]\na = 3\n_high_water = 3\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(1));
        assert_eq!(table.high_water(), 3);
        assert_eq!(notes.len(), 1);
        assert!(matches!(
            &notes[0],
            MergeNote::KeyIdConflict {
                base: Some(1),
                ours: 2,
                theirs: 3,
                kept: 1,
                ..
            }
        ));
    }

    #[test]
    fn merge_key_with_different_ids_without_base_uses_ours() {
        let base = IdLock::new();
        let ours = lock("[items]\na = 2\n_high_water = 2\n");
        let theirs = lock("[items]\na = 3\n_high_water = 3\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(2));
        assert_eq!(table.high_water(), 3);
        assert_eq!(notes.len(), 1);
        assert!(matches!(
            &notes[0],
            MergeNote::KeyIdConflict {
                base: None,
                ours: 2,
                theirs: 3,
                kept: 2,
                ..
            }
        ));
    }

    #[test]
    fn merge_same_id_collision_base_key_wins() {
        let base = lock("[items]\na = 1\n_high_water = 1\n");
        let ours = lock("[items]\na = 1\n_high_water = 1\n");
        let theirs = lock("[items]\nb = 1\n_high_water = 1\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(1));
        assert_eq!(table.id_of(&key("b")), Some(2));
        assert_eq!(table.high_water(), 2);
        assert_eq!(notes.len(), 1);
        assert!(matches!(
            &notes[0],
            MergeNote::IdCollision {
                id: 1,
                winner,
                loser,
                fresh: 2,
                ..
            } if winner == &key("a") && loser == &key("b")
        ));
    }

    #[test]
    fn merge_same_id_collision_without_base_ours_wins() {
        let base = IdLock::new();
        let ours = lock("[items]\na = 1\n_high_water = 1\n");
        let theirs = lock("[items]\nb = 1\n_high_water = 1\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(1));
        assert_eq!(table.id_of(&key("b")), Some(2));
        assert_eq!(table.high_water(), 2);
        assert!(matches!(
            &notes[0],
            MergeNote::IdCollision {
                id: 1,
                winner,
                loser,
                fresh: 2,
                ..
            } if winner == &key("a") && loser == &key("b")
        ));
    }

    #[test]
    fn merge_fresh_ids_start_above_max_high_water() {
        let base = lock("[items]\na = 1\n_high_water = 1\n");
        let ours = lock("[items]\na = 1\n_high_water = 5\n");
        let theirs = lock("[items]\nb = 1\n_high_water = 7\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(1));
        assert_eq!(table.id_of(&key("b")), Some(8));
        assert_eq!(table.high_water(), 8);
        assert!(matches!(&notes[0], MergeNote::IdCollision { fresh: 8, .. }));
    }

    #[test]
    fn merge_multiple_collisions_are_deterministic() {
        let base = lock("[items]\na = 1\nb = 2\n_high_water = 2\n");
        let ours = lock("[items]\na = 1\nb = 2\n_high_water = 2\n");
        let theirs = lock("[items]\nc = 1\nd = 2\n_high_water = 2\n");
        let (first, first_notes) = merge(&base, &ours, &theirs);
        let (second, second_notes) = merge(&base, &ours, &theirs);
        assert_eq!(first, second);
        assert_eq!(first_notes, second_notes);

        let table = first.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), Some(1));
        assert_eq!(table.id_of(&key("b")), Some(2));
        assert_eq!(table.id_of(&key("c")), Some(3));
        assert_eq!(table.id_of(&key("d")), Some(4));
        assert_eq!(table.high_water(), 4);
        assert_eq!(first_notes.len(), 2);
        assert!(matches!(
            &first_notes[0],
            MergeNote::IdCollision {
                id: 1,
                winner,
                loser,
                fresh: 3,
                ..
            } if winner == &key("a") && loser == &key("c")
        ));
        assert!(matches!(
            &first_notes[1],
            MergeNote::IdCollision {
                id: 2,
                winner,
                loser,
                fresh: 4,
                ..
            } if winner == &key("b") && loser == &key("d")
        ));
    }

    #[test]
    fn merge_ignores_keys_deleted_on_both_sides() {
        let base = lock("[items]\na = 1\nb = 2\n_high_water = 2\n");
        let ours = lock("[items]\nb = 2\n_high_water = 2\n");
        let theirs = lock("[items]\nb = 2\n_high_water = 2\n");
        let (merged, notes) = merge(&base, &ours, &theirs);
        assert!(notes.is_empty());
        let table = merged.table("items").unwrap();
        assert_eq!(table.id_of(&key("a")), None);
        assert_eq!(table.id_of(&key("b")), Some(2));
        assert_eq!(table.high_water(), 2);
    }

    #[test]
    fn merge_is_byte_stable() {
        let base = lock("[items]\na = 1\n_high_water = 1\n");
        let ours = lock("[items]\na = 1\nb = 2\n_high_water = 2\n");
        let theirs = lock("[items]\na = 1\nc = 2\n_high_water = 2\n");
        let (merged, _) = merge(&base, &ours, &theirs);
        let expected = "\
[items]
a = 1
b = 2
c = 3
_high_water = 3
";
        assert_eq!(merged.to_toml(), expected);
        let reloaded = IdLock::from_toml(&merged.to_toml()).unwrap();
        assert_eq!(reloaded, merged);
    }

    #[test]
    fn compact_renumbers_densely_in_key_order_and_updates_high_water() {
        let mut lock = IdLock::new();
        let c = key("c");
        let a = key("a");
        let b = key("b");
        let stable = lock.assign_with_policy(
            "items",
            &[a.clone(), b.clone(), c.clone()],
            IdPolicy::Stable,
        );
        assert_eq!(stable.id_of(&a), Some(1));
        assert_eq!(stable.id_of(&b), Some(2));
        assert_eq!(stable.id_of(&c), Some(3));
        // Leave a gap in the stable lock: delete b but keep high water.
        lock.remove("items", &b);
        let previous = lock.clone();
        let compact = lock.assign_with_policy("items", &[c.clone(), a.clone()], IdPolicy::Compact);
        assert_eq!(compact.id_of(&a), Some(1));
        assert_eq!(compact.id_of(&c), Some(2));
        assert_eq!(compact.export(), &[Some(a.clone()), Some(c.clone())]);
        assert_eq!(lock.table("items").unwrap().high_water(), 2);

        let mapping = IdMapping::between(&previous, &lock);
        let items = mapping.table("items").unwrap();
        assert_eq!(items.get(&1), None, "a kept id 1");
        assert_eq!(items.get(&2), None, "deleted b is not mapped");
        assert_eq!(items.get(&3), Some(&2), "c moved 3 -> 2");
        assert_eq!(mapping.changed_count(), 1);
        assert!(mapping.tables.contains_key("items"));
    }

    #[test]
    fn compact_without_existing_lock_starts_at_one() {
        let mut lock = IdLock::new();
        let b = key("b");
        let a = key("a");
        let assignment =
            lock.assign_with_policy("spells", &[b.clone(), a.clone()], IdPolicy::Compact);
        assert_eq!(assignment.id_of(&a), Some(1));
        assert_eq!(assignment.id_of(&b), Some(2));
        assert_eq!(assignment.export(), &[Some(a), Some(b)]);
        assert_eq!(lock.table("spells").unwrap().high_water(), 2);
    }
}
