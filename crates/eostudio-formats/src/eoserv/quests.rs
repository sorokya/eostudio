//! EOSERV/etheos and Deep quest import/export (EO+ `.eqf` dialect).
//!
//! Sources:
//! - EOSERV/etheos: `../etheos/src/quest.cpp:331-342` builds
//!   `QuestDir + "%05i" + ".eqf"` (default `./data/quests/` at
//!   `../etheos/src/eoserv_config.cpp:85`; quest `00000.eqf` is the default
//!   starting quest at `../etheos/src/character.cpp:528-541`) and parses it
//!   with `EOPlus::Quest` (`../etheos/src/eoplus/parse.cpp`).
//! - Deep (EoPub serv_*.epf): the loader reference `../reoserv/src/utils/load_quests.rs:5-60` globs
//!   `data/quests/*.eqf`, takes the file-name text before the first `.` as
//!   `i32`, strips `//` comment lines and blank lines for parsing, and calls
//!   `eoplus::parse_quest`. The project stores the original text (comments
//!   included) and the EO+ dialect; those stripped lines are parse-only.
//!
//! Quests enter the project as symbolic references
//! (`eostudio_core::quest::convert_quest_source_for_import`) and export
//! substitutes locked ids (`export_quest_text`). When a project's quest
//! dialect differs from the EO+ target, export runs the M8 translation
//! (`eostudio_quest::translate`) and copies each `TranslationLoss` into the
//! loss report with the target file and source line.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::project::{Project, QuestDialect, QuestSource};
use eostudio_core::text::{decode_cp1252, encode_cp1252};
use eostudio_quest::{Dialect, LineIndex, LossKind};

use crate::ConflictPolicy;
use crate::conflict::seed_lock;
use crate::loss::{LossAction, LossEntry, LossReport};

use super::EoservError;

/// Classifies an EOSERV/etheos EO+ quest path (`quests/%05i.eqf`) to its id.
pub fn classify_eoserv_path(path: &str) -> Option<u32> {
    classify_eoserv_path_lower(&crate::paths::lower_path(path))
}

pub(crate) fn classify_eoserv_path_lower(lower: &str) -> Option<u32> {
    let rest = lower.strip_prefix("quests/")?;
    if rest.contains('/') {
        return None;
    }
    let stem = rest.strip_suffix(".eqf")?;
    if stem.is_empty() || !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    stem.parse::<u32>().ok()
}

/// Classifies a Deep (EoPub serv_*.epf) quest path per `load_quests.rs:9-30`.
///
/// The loader globs `data/quests/*.eqf` and parses the text before the first
/// `.` of the file name as a signed id; the project only stores non-negative
/// ids, so negative names are reported as not imported.
pub fn classify_deep_path(path: &str) -> Option<u32> {
    classify_deep_path_lower(&crate::paths::lower_path(path))
}

pub(crate) fn classify_deep_path_lower(lower: &str) -> Option<u32> {
    let rest = lower.strip_prefix("quests/")?;
    if rest.contains('/') {
        return None;
    }
    if !rest.ends_with(".eqf") {
        return None;
    }
    let head = rest.split('.').next()?;
    if head.is_empty() || !head.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = head.parse::<i32>().ok()?;
    u32::try_from(id).ok()
}

fn duplicate_quest_id(first: &str, path: &str, id: u32) -> EoservError {
    EoservError::invalid(
        path,
        format!("duplicate quest id {id}; both `{first}` and `{path}` are the same quest"),
    )
}

/// Imports EO+ quest files into `project`, returning the quest count.
///
/// Id 0 (`00000.eqf`, the default etheos quest) cannot be stored by the id
/// lock (`IdLock` rejects zero); it is keyed deterministically as
/// `quest_0000` and its id 0 is restored on export.
pub(crate) fn import(
    entries: &[(String, u32, Vec<u8>)],
    project: &mut Project,
    policy: ConflictPolicy,
    conflicts: &mut crate::ConflictCounts,
) -> Result<usize, EoservError> {
    if entries.is_empty() {
        return Ok(0);
    }
    let mut sorted: Vec<&(String, u32, Vec<u8>)> = entries.iter().collect();
    sorted.sort_by(|left, right| (left.1, &left.0).cmp(&(right.1, &right.0)));

    let existing_keys: Vec<Key> = project.quests.keys().cloned().collect();
    let existing_set: BTreeSet<Key> = existing_keys.iter().cloned().collect();
    let quest_lock = project.lock.table("quests").cloned();
    let mut allocator = KeyAllocator::new(existing_keys);
    let mut seen_ids: BTreeMap<u32, String> = BTreeMap::new();
    let mut pending: Vec<(Key, Vec<u8>)> = Vec::with_capacity(sorted.len());
    for (path, id, bytes) in sorted {
        if let Some(first) = seen_ids.get(id) {
            return Err(duplicate_quest_id(first, path, *id));
        }
        seen_ids.insert(*id, path.clone());
        // Quest id 0 (`00000.eqf`, the default etheos quest) cannot be stored
        // by the id lock; it is keyed deterministically as `quest_0000`.
        let existing_key = if *id == 0 {
            Key::new("quest_0000")
                .ok()
                .filter(|key| existing_set.contains(key))
        } else {
            quest_lock
                .as_ref()
                .and_then(|lock| lock.key_of(*id))
                .cloned()
        };
        let key = if let Some(existing_key) = existing_key {
            let _ = allocator.reserve(existing_key.clone());
            if !conflicts.decide(true, policy) {
                continue;
            }
            existing_key
        } else {
            conflicts.decide(false, policy);
            allocator.allocate("", "quest", *id)
        };
        if *id != 0 {
            seed_lock(&mut project.lock, "quests", &key, *id)
                .map_err(|error| EoservError::invalid(path, error))?;
        }
        pending.push((key, bytes.clone()));
    }

    // Convert typed numeric arguments to symbolic refs after all quest lock
    // ids and the map/table locks are available, then insert the sources.
    let mut converted: Vec<(Key, QuestSource)> = Vec::with_capacity(pending.len());
    for (key, bytes) in pending {
        let source = QuestSource {
            dialect: QuestDialect::EoPlus,
            text: decode_cp1252(&bytes),
        };
        let source = eostudio_core::quest::convert_quest_source_for_import(&source, project);
        converted.push((key, source));
    }
    let count = converted.len();
    for (key, source) in converted {
        project.insert_quest(key, source);
    }
    Ok(count)
}

fn quest_effective_id(project: &Project, key: &Key) -> Option<u32> {
    if let Some(id) = project
        .lock
        .table("quests")
        .and_then(|lock| lock.id_of(key))
    {
        return Some(id);
    }
    // Id 0 cannot be stored in the id lock; import names it quest_0000.
    (key.as_str() == "quest_0000").then_some(0)
}

fn quest_keys_in_order(project: &Project) -> Vec<Key> {
    let mut keys: Vec<Key> = project.quests.keys().cloned().collect();
    keys.sort_by_key(|key| {
        (
            quest_effective_id(project, key).unwrap_or(u32::MAX),
            key.clone(),
        )
    });
    keys
}

/// Assigns stable ids to all quests except the unlocked `quest_0000` (id 0).
pub(crate) fn assign_ids(project: &mut Project) {
    let keys = quest_keys_in_order(project);
    let has_locked_zero = Key::new("quest_0000").ok().is_some_and(|key| {
        project
            .lock
            .table("quests")
            .and_then(|lock| lock.id_of(&key))
            .is_some()
    });
    let assignable: Vec<Key> = keys
        .into_iter()
        .filter(|key| !(key.as_str() == "quest_0000" && !has_locked_zero))
        .collect();
    project.lock.assign_in_place("quests", &assignable);
    project.mark_lock_dirty();
}

fn action_for(kind: LossKind) -> LossAction {
    match kind {
        LossKind::UnsupportedAction
        | LossKind::UnsupportedRule
        | LossKind::BranchDropped
        | LossKind::RuleActionDropped
        | LossKind::GoalMarkerDropped
        | LossKind::HiddenDropped
        | LossKind::DisabledDropped => LossAction::Dropped,
        LossKind::DefaultAdded => LossAction::Defaulted,
        LossKind::ArgumentsTruncated
        | LossKind::MissingArguments
        | LossKind::StateRenamed
        | LossKind::BeginStateAdded
        | LossKind::VersionPacked
        | LossKind::NumberClamped
        | LossKind::TextSanitized => LossAction::Normalised,
        LossKind::UnknownState | LossKind::SemanticNote => LossAction::Approximated,
    }
}

/// Exports project quests as EO+ `quests/%05i.eqf` files.
///
/// A project quest in the original dialect is translated to EO+ first; its
/// translation losses are appended to `losses` with the target file path and
/// source line.
pub(crate) fn export(
    project: &Project,
    losses: &mut LossReport,
) -> Result<Vec<(String, Vec<u8>)>, EoservError> {
    if project.quests.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(project.quests.len());
    for key in quest_keys_in_order(project) {
        let source = project
            .quests
            .get(&key)
            .ok_or_else(|| EoservError::invalid("quests", format!("missing quest `{key}`")))?;
        let id = quest_effective_id(project, &key).ok_or_else(|| {
            EoservError::invalid("quests", format!("no locked id for quest `{key}`"))
        })?;
        let path = format!("quests/{id:05}.eqf");
        let text = if source.dialect == QuestDialect::EoPlus {
            source.text.clone()
        } else {
            let from = eostudio_core::quest::language_dialect(source.dialect);
            let to = Dialect::EoPlus;
            let result = eostudio_quest::translate(&source.text, from, to, &project.quest_catalog);
            let index = LineIndex::new(&source.text);
            for loss in &result.losses {
                let mut entry = LossEntry::new(
                    loss.kind.as_str(),
                    action_for(loss.kind),
                    &path,
                    "quests",
                    key.as_str(),
                    "dialect",
                    loss.message.clone(),
                )
                .old(from.name())
                .new_value(to.name());
                if let Some(span) = loss.span {
                    let line = index.line_col(&source.text, span.start).line;
                    if line > 0 {
                        entry = entry.line(line);
                    }
                }
                losses.push(entry);
            }
            result.text
        };
        let target = QuestSource {
            dialect: QuestDialect::EoPlus,
            text,
        };
        let rendered = eostudio_core::quest::export_quest_text(&target, project)
            .map_err(|message| EoservError::invalid(&path, message))?;
        let bytes = encode_cp1252(&rendered).map_err(|error| {
            EoservError::invalid(&path, format!("quest text cannot be encoded: {error}"))
        })?;
        out.push((path, bytes));
    }
    Ok(out)
}
