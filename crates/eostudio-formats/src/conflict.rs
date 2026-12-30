//! Conflict handling for imports into projects that already contain data.
//!
//! `Overwrite` replaces an existing record or file with the imported one;
//! `Skip` keeps the existing project data (the default). Counts are reported
//! in Output and the loss-report notes tab.

/// What to do when an imported record key or file already exists.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// Keep the existing project record/file and skip the imported one.
    #[default]
    Skip,
    /// Replace the existing project record/file with the imported one.
    Overwrite,
}

impl ConflictPolicy {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "skip" => Some(Self::Skip),
            "overwrite" => Some(Self::Overwrite),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Skip => "skip",
            Self::Overwrite => "overwrite",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Skip => "Skip",
            Self::Overwrite => "Overwrite",
        }
    }
}

/// Imported records/files counted by outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ConflictCounts {
    pub added: usize,
    pub overwritten: usize,
    pub skipped: usize,
}

impl ConflictCounts {
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.overwritten == 0 && self.skipped == 0
    }

    /// Records the decision for one item and returns whether it should be
    /// written into the project.
    pub fn decide(&mut self, exists: bool, policy: ConflictPolicy) -> bool {
        if !exists {
            self.added += 1;
            return true;
        }
        match policy {
            ConflictPolicy::Overwrite => {
                self.overwritten += 1;
                true
            }
            ConflictPolicy::Skip => {
                self.skipped += 1;
                false
            }
        }
    }

    /// Adds counts from a nested import.
    pub fn merge(&mut self, other: Self) {
        self.added += other.added;
        self.overwritten += other.overwritten;
        self.skipped += other.skipped;
    }

    pub fn note(&self, policy: ConflictPolicy) -> String {
        format!(
            "conflicts ({}): {} added, {} overwritten, {} skipped",
            policy.label(),
            self.added,
            self.overwritten,
            self.skipped
        )
    }
}

/// Seeds an imported source id into the lock without failing when another
/// existing project key already owns that numeric id. Existing keys keep
/// their locked ids; an id collision with an unrelated key leaves the new key
/// unlocked (export assigns an id then).
pub fn seed_lock(
    lock: &mut eostudio_core::idlock::IdLock,
    table: &str,
    key: &eostudio_core::keys::Key,
    id: u32,
) -> Result<(), String> {
    if id == 0 {
        return Ok(());
    }
    match lock.insert_if_missing(table, key.clone(), id) {
        Ok(()) => Ok(()),
        Err(eostudio_core::idlock::IdLockError::DuplicateId { .. }) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// The key chosen for one imported record, and whether it should be written
/// (false when an existing numbered record is kept under `Skip`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedKey {
    pub key: eostudio_core::keys::Key,
    pub write: bool,
}

/// Chooses the key for one imported record that has its own number.
///
/// The project's id lock decides: when `id` is already locked in `lock`, the
/// imported record updates (or, under `Skip`, keeps) the record that owns that
/// number, even if the file renamed it. Otherwise it is a new record and gets
/// a fresh unique key from its name; an existing record with the same name is
/// never overwritten.
pub fn resolve_numbered_key(
    lock: Option<&eostudio_core::idlock::TableLock>,
    allocator: &mut eostudio_core::keys::KeyAllocator,
    name: &str,
    fallback_prefix: &str,
    id: u32,
    conflicts: &mut ConflictCounts,
    policy: ConflictPolicy,
) -> ResolvedKey {
    if id > 0
        && let Some(existing) = lock.and_then(|lock| lock.key_of(id)).cloned()
    {
        let _ = allocator.reserve(existing.clone());
        let write = conflicts.decide(true, policy);
        return ResolvedKey {
            key: existing,
            write,
        };
    }
    conflicts.decide(false, policy);
    ResolvedKey {
        key: allocator.allocate(name, fallback_prefix, id),
        write: true,
    }
}

/// Chooses the key for one imported record that has no number of its own and
/// is identified by its name/key instead (for example an EOSERV home without
/// an innkeeper number). A matching key updates or is kept; a new one gets a
/// unique key.
pub fn resolve_key(
    existing: &std::collections::BTreeSet<eostudio_core::keys::Key>,
    allocator: &mut eostudio_core::keys::KeyAllocator,
    name: &str,
    fallback_prefix: &str,
    id: u32,
    conflicts: &mut ConflictCounts,
    policy: ConflictPolicy,
) -> Option<eostudio_core::keys::Key> {
    let base = eostudio_core::keys::KeyAllocator::base_key(name, fallback_prefix, id);
    if existing.contains(&base) {
        conflicts.decide(true, policy).then_some(base)
    } else {
        conflicts.decide(false, policy);
        Some(allocator.allocate(name, fallback_prefix, id))
    }
}
