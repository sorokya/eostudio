//! REOSERV folder import and export (release 0.2.0).
//!
//! Build output is a folder to copy over a REOSERV folder:
//! - `data/pub/*` — the client pubs and the server pubs `din001.eid`,
//!   `dsm001.emf`, `dtd001.edf`, `dts001.esf` and `ttd001.etf`
//!   (https://reoserv.net/docs/pubs);
//! - `data/maps/*.emf` — the EMF maps (same layout as Vanilla/EOSERV);
//! - `data/quests/*.eqf` — EO+ quests, translating original-dialect quests;
//! - `config/Arenas.ron` — the arena list, formatted like REOSERV's own file.
//!
//! Import accepts that folder layout or a standalone `Arenas.ron`,
//! `Arenas.local.ron`, `arenas.toml` or `Arenas.toml`. `Arenas.local.ron`
//! replaces fields of `Arenas.ron` as config-rs does in
//! `../reoserv/src/arenas.rs:25-45`.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::project::Project;
use eostudio_core::schema::{BuildKind, FileMap};
use thiserror::Error;

use crate::arenas::{self, ArenaSpec, Place};
use crate::eoserv::{self, EoservFile, EoservImportReport};
use crate::loss::{LossAction, LossEntry, LossReport};

pub mod ron;

use ron::{RonError, RonValue};

/// Template path under the project's passthrough tree for an imported
/// `config/Arenas.ron` (keeps comments and formatting when nothing changed).
pub const ARENAS_TEMPLATE: &str = "reoserv/config/Arenas.ron";

/// One in-memory REOSERV file with a forward-slash relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReoservFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// What a REOSERV import read and wrote.
#[derive(Debug, Clone, Default)]
pub struct ReoservImportReport {
    pub counts: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
    pub passthrough: Vec<String>,
    pub losses: LossReport,
    pub conflicts: crate::ConflictCounts,
    pub dangling_refs: Vec<eostudio_core::link::DanglingRef>,
    pub link: eostudio_core::link::LinkReport,
}

/// Files and loss report produced by a REOSERV export.
#[derive(Debug, Clone)]
pub struct ReoservExport {
    pub files: Vec<ReoservFile>,
    pub losses: LossReport,
}

#[derive(Debug, Error)]
pub enum ReoservError {
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{path}: {message}")]
    Ron { path: String, message: String },
    #[error("{path}: {message}")]
    Toml { path: String, message: String },
    #[error("{0}")]
    Eoserv(#[from] eoserv::EoservError),
}

impl ReoservError {
    fn invalid(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Invalid {
            path: path.into(),
            message: message.into(),
        }
    }
}

fn normalize_files(files: &[ReoservFile]) -> Vec<ReoservFile> {
    let mut normalized: Vec<ReoservFile> = files
        .iter()
        .map(|file| ReoservFile {
            path: file.path.replace('\\', "/"),
            bytes: file.bytes.clone(),
        })
        .collect();
    normalized.sort_by(|left, right| left.path.cmp(&right.path));
    normalized
}

/// Strips a leading `data/` folder (or a parent ending in `/data/`) from a
/// REOSERV layout path.
fn strip_data(path: &str) -> Option<&str> {
    let lower = path.to_ascii_lowercase();
    let index = if lower.starts_with("data/") {
        0
    } else {
        let pos = lower.rfind("/data/")?;
        pos + 1
    };
    if index > 0 && path.as_bytes().get(index - 1) != Some(&b'/') {
        return None;
    }
    path.get(index + "data/".len()..)
}

fn arena_file_role(path: &str) -> Option<&'static str> {
    let lower = crate::paths::lower_path(path);
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    match base {
        "arenas.ron" => Some("ron_base"),
        "arenas.local.ron" => Some("ron_local"),
        "arenas.toml" => Some("toml_base"),
        "arenas.local.toml" => Some("toml_local"),
        _ => None,
    }
}

fn parse_i32(value: &RonValue, path: &str, what: &str) -> Result<i64, ReoservError> {
    let number = value.as_i64().ok_or_else(|| {
        ReoservError::invalid(
            path,
            format!("{what} must be a number, not {}", value.kind_name()),
        )
    })?;
    if number < i64::from(i32::MIN) || number > i64::from(i32::MAX) {
        return Err(ReoservError::invalid(
            path,
            format!("{what} {number} is outside the 32-bit integer range"),
        ));
    }
    Ok(number)
}

fn parse_ron_coord(value: &RonValue, path: &str, what: &str) -> Result<(i64, i64), ReoservError> {
    if !matches!(value, RonValue::Struct(_)) {
        return Err(ReoservError::invalid(
            path,
            format!("{what} must be a struct with x and y"),
        ));
    }
    let x = value
        .field("x")
        .ok_or_else(|| ReoservError::invalid(path, format!("{what} has no x")))?;
    let y = value
        .field("y")
        .ok_or_else(|| ReoservError::invalid(path, format!("{what} has no y")))?;
    Ok((
        parse_i32(x, path, &format!("{what} x"))?,
        parse_i32(y, path, &format!("{what} y"))?,
    ))
}

fn parse_ron_spawns(value: &RonValue, path: &str) -> Result<Vec<Place>, ReoservError> {
    let list = value
        .as_list()
        .ok_or_else(|| ReoservError::invalid(path, "spawns must be a list of from/to places"))?;
    let mut places = Vec::with_capacity(list.len().min(arenas::MAX_PLACES + 1));
    for (index, item) in list.iter().enumerate() {
        if !matches!(item, RonValue::Struct(_)) {
            return Err(ReoservError::invalid(
                path,
                format!("spawn {} must be a struct with from and to", index + 1),
            ));
        }
        let from = item.field("from").ok_or_else(|| {
            ReoservError::invalid(path, format!("spawn {} has no from", index + 1))
        })?;
        let to = item
            .field("to")
            .ok_or_else(|| ReoservError::invalid(path, format!("spawn {} has no to", index + 1)))?;
        let (from_x, from_y) = parse_ron_coord(from, path, &format!("spawn {} from", index + 1))?;
        let (to_x, to_y) = parse_ron_coord(to, path, &format!("spawn {} to", index + 1))?;
        places.push(Place {
            from_x,
            from_y,
            to_x,
            to_y,
        });
    }
    Ok(places)
}

fn parse_ron_arenas_value(
    root: &RonValue,
    path: &str,
    base_dir: Option<&RonValue>,
) -> Result<Vec<ArenaSpec>, ReoservError> {
    // config-rs merges named root fields: local replaces a list whole.
    let list_value = if let Some(local) = root.field("arenas") {
        Some(local)
    } else {
        base_dir.and_then(|base| base.field("arenas"))
    };
    let Some(value) = list_value else {
        return Ok(Vec::new());
    };
    let list = value
        .as_list()
        .ok_or_else(|| ReoservError::invalid(path, "arenas must be a list of arena structs"))?;
    let mut out = Vec::with_capacity(list.len());
    for (index, item) in list.iter().enumerate() {
        if !matches!(item, RonValue::Struct(_)) {
            return Err(ReoservError::invalid(
                path,
                format!("arena {} must be a struct", index + 1),
            ));
        }
        let map = item.field("map").ok_or_else(|| {
            ReoservError::invalid(path, format!("arena {} has no map", index + 1))
        })?;
        let map_id = parse_i32(map, path, &format!("arena {} map", index + 1))?;
        let rate = match item.field("rate").or_else(|| item.field("time")) {
            Some(value) => parse_i32(value, path, &format!("arena {} rate", index + 1))?,
            None => {
                return Err(ReoservError::invalid(
                    path,
                    format!("arena {} has no rate", index + 1),
                ));
            }
        };
        let block = match item.field("block") {
            Some(value) => parse_i32(value, path, &format!("arena {} block", index + 1))?,
            None => {
                return Err(ReoservError::invalid(
                    path,
                    format!("arena {} has no block", index + 1),
                ));
            }
        };
        let spawns = item.field("spawns").ok_or_else(|| {
            ReoservError::invalid(path, format!("arena {} has no spawns", index + 1))
        })?;
        let enabled = item
            .field("enabled")
            .map(|value| match value {
                RonValue::Bool(value) => *value,
                _ => value.as_i64().map_or(true, |number| number != 0),
            })
            .unwrap_or(true);
        out.push(ArenaSpec {
            map_id,
            enabled,
            time_ticks: arenas::real_seconds_to_ticks(rate),
            fighters: block,
            places: parse_ron_spawns(spawns, path)?,
        });
    }
    Ok(out)
}

fn parse_ron_file(path: &str, bytes: &[u8]) -> Result<RonValue, ReoservError> {
    let text = std::str::from_utf8(bytes).map_err(|error| ReoservError::Ron {
        path: path.to_owned(),
        message: format!("invalid UTF-8: {error}"),
    })?;
    let value = ron::parse(text).map_err(|error: RonError| ReoservError::Ron {
        path: path.to_owned(),
        message: error.to_string(),
    })?;
    if !matches!(value, RonValue::Struct(_)) {
        return Err(ReoservError::invalid(
            path,
            "the file must be a struct, not a list or scalar",
        ));
    }
    Ok(value)
}

fn toml_value_i64(value: &toml::Value) -> Option<i64> {
    match value {
        toml::Value::Integer(value) => Some(*value),
        toml::Value::Float(value) if value.fract() == 0.0 => Some(*value as i64),
        toml::Value::String(text) => text.trim().parse().ok(),
        toml::Value::Boolean(value) => Some(i64::from(*value)),
        _ => None,
    }
}

fn parse_toml_coord(
    value: &toml::Value,
    path: &str,
    what: &str,
) -> Result<(i64, i64), ReoservError> {
    let table = value.as_table().ok_or_else(|| {
        ReoservError::invalid(path, format!("{what} must be a table with x and y"))
    })?;
    let x = table
        .get("x")
        .and_then(toml_value_i64)
        .ok_or_else(|| ReoservError::invalid(path, format!("{what} has no integer x")))?;
    let y = table
        .get("y")
        .and_then(toml_value_i64)
        .ok_or_else(|| ReoservError::invalid(path, format!("{what} has no integer y")))?;
    Ok((x, y))
}

fn parse_toml_arenas(path: &str, bytes: &[u8]) -> Result<Vec<ArenaSpec>, ReoservError> {
    let text = std::str::from_utf8(bytes).map_err(|error| ReoservError::Toml {
        path: path.to_owned(),
        message: format!("invalid UTF-8: {error}"),
    })?;
    let root: toml::Value = toml::from_str(text).map_err(|error| ReoservError::Toml {
        path: path.to_owned(),
        message: error.to_string(),
    })?;
    let table = root
        .as_table()
        .ok_or_else(|| ReoservError::invalid(path, "the file must be a TOML table"))?;
    let Some(list) = table.get("arenas") else {
        return Ok(Vec::new());
    };
    let list = list.as_array().ok_or_else(|| {
        ReoservError::invalid(path, "arenas must be an array of [[arenas]] tables")
    })?;
    let mut out = Vec::with_capacity(list.len());
    for (index, item) in list.iter().enumerate() {
        let arena = item.as_table().ok_or_else(|| {
            ReoservError::invalid(path, format!("arena {} must be a table", index + 1))
        })?;
        let map = arena.get("map").and_then(toml_value_i64).ok_or_else(|| {
            ReoservError::invalid(path, format!("arena {} has no map", index + 1))
        })?;
        let rate = arena
            .get("rate")
            .or_else(|| arena.get("time"))
            .and_then(toml_value_i64)
            .ok_or_else(|| {
                ReoservError::invalid(path, format!("arena {} has no rate", index + 1))
            })?;
        let block = arena.get("block").and_then(toml_value_i64).unwrap_or(0);
        let enabled = arena
            .get("enabled")
            .map(|value| match value {
                toml::Value::Boolean(value) => *value,
                other => toml_value_i64(other).map_or(true, |number| number != 0),
            })
            .unwrap_or(true);
        let spawns = arena
            .get("spawns")
            .and_then(toml::Value::as_array)
            .ok_or_else(|| {
                ReoservError::invalid(path, format!("arena {} has no spawns list", index + 1))
            })?;
        let mut places = Vec::with_capacity(spawns.len().min(arenas::MAX_PLACES + 1));
        for (spawn_index, spawn) in spawns.iter().enumerate() {
            let spawn = spawn.as_table().ok_or_else(|| {
                ReoservError::invalid(
                    path,
                    format!(
                        "arena {} spawn {} must be a table",
                        index + 1,
                        spawn_index + 1
                    ),
                )
            })?;
            let from = spawn.get("from").ok_or_else(|| {
                ReoservError::invalid(
                    path,
                    format!("arena {} spawn {} has no from", index + 1, spawn_index + 1),
                )
            })?;
            let to = spawn.get("to").ok_or_else(|| {
                ReoservError::invalid(
                    path,
                    format!("arena {} spawn {} has no to", index + 1, spawn_index + 1),
                )
            })?;
            let (from_x, from_y) = parse_toml_coord(
                from,
                path,
                &format!("arena {} spawn {} from", index + 1, spawn_index + 1),
            )?;
            let (to_x, to_y) = parse_toml_coord(
                to,
                path,
                &format!("arena {} spawn {} to", index + 1, spawn_index + 1),
            )?;
            places.push(Place {
                from_x,
                from_y,
                to_x,
                to_y,
            });
        }
        out.push(ArenaSpec {
            map_id: map,
            enabled,
            time_ticks: arenas::real_seconds_to_ticks(rate),
            fighters: block,
            places,
        });
    }
    Ok(out)
}

fn clamp_places(
    places: Vec<Place>,
    loss_label: &str,
    arena_label: &str,
    losses: &mut LossReport,
) -> Vec<Place> {
    let mut clamped_any = false;
    let places: Vec<Place> = places
        .into_iter()
        .map(|place| {
            let (fx, fc1) = arenas::clamp_tile(place.from_x);
            let (fy, fc2) = arenas::clamp_tile(place.from_y);
            let (tx, tc1) = arenas::clamp_tile(place.to_x);
            let (ty, tc2) = arenas::clamp_tile(place.to_y);
            if fc1 || fc2 || tc1 || tc2 {
                clamped_any = true;
            }
            Place {
                from_x: fx,
                from_y: fy,
                to_x: tx,
                to_y: ty,
            }
        })
        .collect();
    if clamped_any {
        losses.push(LossEntry::new(
            "place-clamped",
            LossAction::Normalised,
            loss_label,
            arenas::TABLE,
            arena_label,
            "places",
            "place tiles outside 0..252 were clamped to the arena file's range",
        ));
    }
    places
}

/// Imports REOSERV arena config files into the project's arenas table.
fn import_arenas(
    files: &[ReoservFile],
    project: &mut Project,
    report: &mut ReoservImportReport,
    policy: crate::ConflictPolicy,
) -> Result<usize, ReoservError> {
    enum Chosen {
        Ron {
            path: String,
            base: RonValue,
            local: Option<RonValue>,
            base_bytes: Vec<u8>,
            has_local: bool,
        },
        Toml {
            path: String,
            bytes: Vec<u8>,
        },
    }
    let mut ron_base: Option<(String, Vec<u8>)> = None;
    let mut ron_local: Option<(String, Vec<u8>)> = None;
    let mut toml_base: Option<(String, Vec<u8>)> = None;
    let mut toml_local: Option<(String, Vec<u8>)> = None;
    for file in files {
        let Some(role) = arena_file_role(&file.path) else {
            continue;
        };
        match role {
            "ron_base" => ron_base = Some((file.path.clone(), file.bytes.clone())),
            "ron_local" => ron_local = Some((file.path.clone(), file.bytes.clone())),
            "toml_base" => toml_base = Some((file.path.clone(), file.bytes.clone())),
            "toml_local" => toml_local = Some((file.path.clone(), file.bytes.clone())),
            _ => {}
        }
    }
    let Some(chosen) = (if let Some((path, bytes)) = ron_base {
        let base = parse_ron_file(&path, &bytes)?;
        let local = match &ron_local {
            Some((local_path, local_bytes)) => Some(parse_ron_file(local_path, local_bytes)?),
            None => None,
        };
        let has_local = local.is_some() || toml_base.is_some() || toml_local.is_some();
        Some(Chosen::Ron {
            path,
            base,
            local,
            base_bytes: bytes,
            has_local,
        })
    } else if let Some((path, bytes)) = toml_local.or(toml_base) {
        Some(Chosen::Toml { path, bytes })
    } else {
        None
    }) else {
        return Ok(0);
    };

    let (source_path, specs) = match &chosen {
        Chosen::Ron {
            path, base, local, ..
        } => {
            let raw = parse_ron_arenas_value(local.as_ref().unwrap_or(base), path, Some(base))?;
            (path.clone(), raw)
        }
        Chosen::Toml { path, bytes } => {
            let specs = parse_toml_arenas(path, bytes)?;
            (path.clone(), specs)
        }
    };
    let mut imported = Vec::with_capacity(specs.len());
    for mut spec in specs {
        spec.places = clamp_places(
            spec.places,
            &source_path,
            &spec.map_id.to_string(),
            &mut report.losses,
        );
        imported.push((spec.map_id, spec));
    }
    let existing: Vec<Key> = project
        .tables
        .get(arenas::TABLE)
        .map(|records| records.keys().cloned().collect())
        .unwrap_or_default();
    let existing_set: BTreeSet<Key> = existing.iter().cloned().collect();
    let mut allocator = KeyAllocator::new(existing);
    let count = arenas::apply_arena_import(
        project,
        imported,
        &existing_set,
        &mut allocator,
        policy,
        &mut report.conflicts,
        &mut report.warnings,
        &source_path,
        &mut report.losses,
    );
    if let Chosen::Ron {
        base_bytes,
        has_local: false,
        ..
    } = &chosen
    {
        let template = ARENAS_TEMPLATE.to_owned();
        if report
            .conflicts
            .decide(project.passthrough.contains_key(&template), policy)
        {
            project.insert_passthrough(template, base_bytes.clone());
        }
    }
    Ok(count)
}

/// Checks a REOSERV arena config file (`Arenas.ron`, `Arenas.local.ron`,
/// `arenas.toml` or `Arenas.toml`) syntax without touching a project.
pub fn validate_arena_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    let Some(role) = arena_file_role(path) else {
        return Err("not a REOSERV arena file".to_owned());
    };
    if role.starts_with("ron") {
        parse_ron_file(path, bytes)
            .map(|_| ())
            .map_err(|error| error.to_string())
    } else {
        parse_toml_arenas(path, bytes)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// Imports REOSERV files into `project`.
pub fn import(
    files: &[ReoservFile],
    project: &mut Project,
) -> Result<ReoservImportReport, ReoservError> {
    import_with_policy(files, project, crate::ConflictPolicy::Skip)
}

/// Imports REOSERV files applying `policy` per record and file.
pub fn import_with_policy(
    files: &[ReoservFile],
    project: &mut Project,
    policy: crate::ConflictPolicy,
) -> Result<ReoservImportReport, ReoservError> {
    import_with_policy_mode(files, project, policy, true)
}

pub(crate) fn import_with_policy_mode(
    files: &[ReoservFile],
    project: &mut Project,
    policy: crate::ConflictPolicy,
    link: bool,
) -> Result<ReoservImportReport, ReoservError> {
    let mut report = ReoservImportReport {
        losses: LossReport::new("import", "reoserv", "project"),
        ..ReoservImportReport::default()
    };
    for schema in project.schemas.values() {
        report.counts.insert(schema.table.clone(), 0);
    }
    report.counts.entry("maps".to_owned()).or_insert(0);
    report.counts.entry("quests".to_owned()).or_insert(0);
    let normalized = normalize_files(files);
    let file_map = FileMap::for_project(project);
    let mut pub_files: Vec<EoservFile> = Vec::new();
    let mut map_files: Vec<(String, u32, Vec<u8>)> = Vec::new();
    let mut quest_files: Vec<(String, u32, Vec<u8>)> = Vec::new();
    let mut arena_files: Vec<ReoservFile> = Vec::new();
    let mut passthrough: Vec<ReoservFile> = Vec::new();
    for file in normalized {
        let original = file.path.clone();
        if let Some(role) = arena_file_role(&original) {
            let _ = role;
            arena_files.push(file);
            continue;
        }
        if let Some(stripped) = strip_data(&original) {
            let lower = crate::paths::lower_path(stripped);
            if let Some(matched) = file_map.classify_for_build(&lower, BuildKind::Reoserv) {
                let canonical = matched.path.clone();
                pub_files.push(EoservFile {
                    path: canonical,
                    bytes: file.bytes,
                });
                continue;
            }
            if let Some(id) = eoserv::maps::classify_etheos_path(&lower) {
                map_files.push((format!("maps/{:05}.emf", id), id, file.bytes));
                continue;
            }
            if let Some(id) = eoserv::quests::classify_deep_path(&lower) {
                let _ = id;
                quest_files.push((lower, id, file.bytes));
                continue;
            }
        }
        // Standalone `Arenas.ron` at the top level was handled above; other
        // files are kept verbatim under passthrough/reoserv/.
        passthrough.push(file);
    }

    if !pub_files.is_empty() {
        let mut sub = EoservImportReport {
            losses: LossReport::new("import", "reoserv", "project"),
            ..EoservImportReport::default()
        };
        eoserv::pubs::import_for_build(&pub_files, project, &mut sub, policy, BuildKind::Reoserv)?;
        for (table, count) in sub.counts {
            report.counts.insert(table, count);
        }
        report.warnings.extend(sub.warnings);
        report.passthrough.extend(sub.passthrough);
        report.conflicts.merge(sub.conflicts);
        report.losses.extend(sub.losses);
        report.link.merge_linked(&sub.link);
    }
    if !map_files.is_empty() {
        let mut warnings = Vec::new();
        let count = eoserv::maps::import(
            &map_files,
            project,
            &mut warnings,
            policy,
            &mut report.conflicts,
        )?;
        report.counts.insert("maps".to_owned(), count);
        report.warnings.extend(warnings);
    }
    if !quest_files.is_empty() {
        let count = eoserv::quests::import(&quest_files, project, policy, &mut report.conflicts)?;
        report.counts.insert("quests".to_owned(), count);
    }
    if !arena_files.is_empty() {
        let count = import_arenas(&arena_files, project, &mut report, policy)?;
        report.counts.insert(arenas::TABLE.to_owned(), count);
    }
    for file in passthrough {
        let relative = format!("reoserv/{}", file.path);
        if !report
            .conflicts
            .decide(project.passthrough.contains_key(&relative), policy)
        {
            continue;
        }
        report.passthrough.push(file.path.clone());
        project.insert_passthrough(relative, file.bytes);
    }
    project.mark_manifest_dirty();
    project.mark_lock_dirty();
    if link {
        let link = eostudio_core::link::link_project(project);
        report.dangling_refs = link.dangling_refs.clone();
        report.warnings.extend(link.dangling_warnings.clone());
        report.link = link;
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// Export
// ---------------------------------------------------------------------------

/// One arena as written to `config/Arenas.ron`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RonArena {
    map: i64,
    rate: i64,
    block: i64,
    places: Vec<Place>,
}

fn ron_value_to_arenas(value: &RonValue) -> Option<Vec<RonArena>> {
    let list = value.field("arenas")?.as_list()?;
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        if !matches!(item, RonValue::Struct(_)) {
            return None;
        }
        let map = item.field("map")?.as_i64()?;
        let rate = item
            .field("rate")
            .or_else(|| item.field("time"))?
            .as_i64()?;
        let block = item.field("block")?.as_i64()?;
        let spawns = item.field("spawns")?.as_list()?;
        let mut places = Vec::with_capacity(spawns.len());
        for spawn in spawns {
            let from = spawn.field("from")?;
            let to = spawn.field("to")?;
            places.push(Place {
                from_x: from.field("x")?.as_i64()?,
                from_y: from.field("y")?.as_i64()?,
                to_x: to.field("x")?.as_i64()?,
                to_y: to.field("y")?.as_i64()?,
            });
        }
        out.push(RonArena {
            map,
            rate,
            block,
            places,
        });
    }
    Some(out)
}

fn write_ron_arenas(arenas: &[RonArena]) -> Vec<u8> {
    let mut out = String::new();
    out.push_str("(\n");
    if arenas.is_empty() {
        out.push_str("  arenas: []\n");
        out.push_str(")\n");
        return out.into_bytes();
    }
    out.push_str("  arenas: [\n");
    for (index, arena) in arenas.iter().enumerate() {
        out.push_str("    (\n");
        out.push_str(&format!("      map: {},\n", arena.map));
        out.push_str(&format!("      rate: {},\n", arena.rate));
        out.push_str(&format!("      block: {},\n", arena.block));
        if arena.places.is_empty() {
            out.push_str("      spawns: []\n");
        } else {
            out.push_str("      spawns: [\n");
            for place in &arena.places {
                out.push_str(&format!(
                    "        ( from: ( x: {}, y: {} ), to: ( x: {}, y: {} ) ), \n",
                    place.from_x, place.from_y, place.to_x, place.to_y
                ));
            }
            out.push_str("      ]\n");
        }
        out.push_str("    )");
        if index + 1 < arenas.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n");
    out.push_str(")\n");
    out.into_bytes()
}

fn export_arenas(project: &Project, losses: &mut LossReport) -> Vec<u8> {
    let mut rows: BTreeMap<i64, RonArena> = BTreeMap::new();
    let mut order: Vec<i64> = Vec::new();
    for (key, map_id, mut spec) in arenas::project_arenas(project) {
        if !spec.enabled {
            losses.push(LossEntry::new(
                "disabled-arena-left-out",
                LossAction::Dropped,
                arenas::REOSERV_FILE,
                arenas::TABLE,
                key.as_str(),
                "enabled",
                "REOSERV has no disabled arenas; this arena is left out of config/Arenas.ron",
            ));
            continue;
        }
        if map_id <= 0 {
            losses.push(LossEntry::new(
                "arena-no-map",
                LossAction::Dropped,
                arenas::REOSERV_FILE,
                arenas::TABLE,
                key.as_str(),
                "map",
                "the arena names no map and is left out of config/Arenas.ron",
            ));
            continue;
        }
        if rows.contains_key(&map_id) {
            losses.push(LossEntry::new(
                "arena-map-twice",
                LossAction::Dropped,
                arenas::REOSERV_FILE,
                arenas::TABLE,
                key.as_str(),
                "map",
                format!("a second arena on map {map_id} is left out of config/Arenas.ron"),
            ));
            continue;
        }
        let (seconds, rounded) = arenas::ticks_to_real_seconds(spec.time_ticks);
        if rounded {
            losses.push(
                LossEntry::new(
                    "time-rounded",
                    LossAction::Normalised,
                    arenas::REOSERV_FILE,
                    arenas::TABLE,
                    key.as_str(),
                    "time",
                    "REOSERV counts whole real seconds; the time between rounds is rounded",
                )
                .old(arenas::seconds_text(spec.time_ticks))
                .new_value(seconds.to_string()),
            );
        }
        let bounds = arenas::map_bounds_for_id(project, map_id);
        let mut places = Vec::with_capacity(spec.places.len());
        for place in spec.places {
            if let Some(bounds) = bounds {
                let from_ok = arenas::tile_in_bounds((place.from_x, place.from_y), bounds);
                let to_ok = arenas::tile_in_bounds((place.to_x, place.to_y), bounds);
                if !from_ok || !to_ok {
                    losses.push(LossEntry::new(
                        "place-off-map",
                        LossAction::Dropped,
                        arenas::REOSERV_FILE,
                        arenas::TABLE,
                        key.as_str(),
                        "places",
                        format!(
                            "place ({},{}) to ({},{}) points outside map {map_id}; left out of config/Arenas.ron",
                            place.from_x, place.from_y, place.to_x, place.to_y
                        ),
                    ));
                    continue;
                }
            }
            if places.len() == arenas::MAX_PLACES {
                losses.push(LossEntry::new(
                    "places-truncated",
                    LossAction::Dropped,
                    arenas::REOSERV_FILE,
                    arenas::TABLE,
                    key.as_str(),
                    "places",
                    format!(
                        "only the first {} places fit in the arena file",
                        arenas::MAX_PLACES
                    ),
                ));
                break;
            }
            places.push(place);
        }
        spec.places = places;
        rows.insert(
            map_id,
            RonArena {
                map: map_id,
                rate: seconds,
                block: spec.fighters,
                places: spec.places,
            },
        );
        order.push(map_id);
    }
    let mut arenas: Vec<RonArena> = Vec::with_capacity(rows.len());
    for map_id in order {
        if let Some(arena) = rows.remove(&map_id) {
            arenas.push(arena);
        }
    }
    if let Some(template) = project.passthrough.get(ARENAS_TEMPLATE)
        && let Ok(text) = std::str::from_utf8(template)
        && let Ok(value) = ron::parse(text)
    {
        if ron_value_to_arenas(&value).as_deref() == Some(arenas.as_slice()) {
            return template.clone();
        }
        if text.contains("//") || text.contains("/*") {
            losses.push(LossEntry::new(
                "comments-lost",
                LossAction::Normalised,
                arenas::REOSERV_FILE,
                arenas::TABLE,
                "",
                "file",
                "the arenas changed, so comments and formatting in the imported config/Arenas.ron were not kept",
            ));
        }
    }
    write_ron_arenas(&arenas)
}

fn classify_export_path(path: &str) -> String {
    if path.starts_with("data/") {
        path.to_owned()
    } else {
        format!("data/{path}")
    }
}

/// Exports the project as a REOSERV folder file list.
pub fn export(project: &mut Project) -> Result<ReoservExport, ReoservError> {
    eoserv::assign_export_ids(project, BuildKind::Reoserv)?;
    let mut losses = LossReport::new("export", "project", "reoserv");
    let mut out: Vec<ReoservFile> = Vec::new();

    let pub_files = eoserv::pubs::export_for_build(project, &mut losses, BuildKind::Reoserv)?;
    out.extend(pub_files.into_iter().map(|file| ReoservFile {
        path: classify_export_path(&file.path),
        bytes: file.bytes,
    }));
    for (path, bytes) in eoserv::maps::export(project, &mut losses)? {
        out.push(ReoservFile {
            path: classify_export_path(&path),
            bytes,
        });
    }
    for (path, bytes) in eoserv::quests::export(project, &mut losses)? {
        out.push(ReoservFile {
            path: classify_export_path(&path),
            bytes,
        });
    }
    out.push(ReoservFile {
        path: arenas::REOSERV_FILE.to_owned(),
        bytes: export_arenas(project, &mut losses),
    });

    // Files kept verbatim under passthrough/reoserv/ are copied back unless a
    // managed output already owns that path.
    let managed: BTreeSet<String> = out.iter().map(|file| file.path.clone()).collect();
    for (relative, bytes) in &project.passthrough {
        let Some(rest) = relative.strip_prefix("reoserv/") else {
            continue;
        };
        if rest == "config/Arenas.ron" || managed.contains(rest) {
            continue;
        }
        out.push(ReoservFile {
            path: rest.to_owned(),
            bytes: bytes.clone(),
        });
    }

    out.sort_by(|left, right| left.path.cmp(&right.path));
    let mut seen = BTreeSet::new();
    out.retain(|file| seen.insert(file.path.clone()));
    project.mark_lock_dirty();
    Ok(ReoservExport { files: out, losses })
}

/// Whether `path` is one of the built-in REOSERV files the importer reads.
pub fn recognizes_data(path: &str) -> bool {
    let lower = crate::paths::lower_path(path);
    if arena_file_role(path).is_some() {
        return true;
    }
    let Some(stripped) = strip_data(path) else {
        return false;
    };
    let _ = lower;
    let stripped = crate::paths::lower_path(stripped);
    let map = FileMap::for_preset(eostudio_core::schema::presets::DEFAULT_PRESET);
    map.classify_for_build(&stripped, BuildKind::Reoserv)
        .is_some()
        || eoserv::maps::classify_etheos_path(&stripped).is_some()
        || eoserv::quests::classify_deep_path(&stripped).is_some()
}

/// Whether `path` is a REOSERV data file of `project`.
pub fn recognizes_data_in(project: &Project, path: &str) -> bool {
    if arena_file_role(path).is_some() {
        return true;
    }
    let Some(stripped) = strip_data(path) else {
        return false;
    };
    let stripped = crate::paths::lower_path(stripped);
    FileMap::for_project(project)
        .classify_for_build(&stripped, BuildKind::Reoserv)
        .is_some()
        || eoserv::maps::classify_etheos_path(&stripped).is_some()
        || eoserv::quests::classify_deep_path(&stripped).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_project_with_map() -> Project {
        let mut project = Project::from_preset("0.3.x", "Arenas").expect("preset");
        let map = eostudio_core::edit::new_project_map(&project, "Arena Map", 60, 60);
        let key = Key::new("arena_map").expect("key");
        project.insert_map_document(key.clone(), map);
        project
            .lock
            .insert_if_missing("maps", key, 46)
            .expect("lock");
        project
    }

    #[test]
    fn ron_import_and_export_round_trip_verbatim_with_comments() {
        let source = b"// keep this comment\n(\n  arenas: [\n    (\n      map: 46,\n      rate: 90,\n      block: 4,\n      spawns: [\n        ( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) ), \n      ]\n    ),\n  ]\n)\n";
        let mut project = minimal_project_with_map();
        let report = import(
            &[ReoservFile {
                path: "config/Arenas.ron".into(),
                bytes: source.to_vec(),
            }],
            &mut project,
        )
        .expect("import");
        assert_eq!(report.counts["arenas"], 1);
        let exported = export(&mut project).expect("export");
        let arenas = exported
            .files
            .iter()
            .find(|file| file.path == "config/Arenas.ron")
            .expect("arenas file");
        assert_eq!(arenas.bytes, source);
    }

    #[test]
    fn ron_import_reads_local_override_and_toml() {
        let base = br#"(
  arenas: [
    ( map: 46, rate: 90, block: 4, spawns: [ ( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) ) ] ),
  ]
)"#;
        let local = br#"(
  arenas: [
    ( map: 46, rate: 30, block: 2, spawns: [ ( from: ( x: 11, y: 44 ), to: ( x: 12, y: 24 ) ) ] ),
  ]
)"#;
        let mut project = minimal_project_with_map();
        import(
            &[
                ReoservFile {
                    path: "config/Arenas.ron".into(),
                    bytes: base.to_vec(),
                },
                ReoservFile {
                    path: "config/Arenas.local.ron".into(),
                    bytes: local.to_vec(),
                },
            ],
            &mut project,
        )
        .expect("import local");
        let schema = project.schema("arenas").expect("schema").clone();
        let record = project.tables["arenas"].values().next().expect("record");
        let spec = arenas::extract(&schema, record, 46);
        assert_eq!(spec.time_ticks, 30 * 16);
        assert_eq!(spec.fighters, 2);

        let toml = br#"
[[arenas]]
map = 46
rate = 60
block = 3
spawns = [{ from = { x = 1, y = 2 }, to = { x = 3, y = 4 } }]
"#;
        let mut project = minimal_project_with_map();
        import(
            &[ReoservFile {
                path: "arenas.toml".into(),
                bytes: toml.to_vec(),
            }],
            &mut project,
        )
        .expect("import toml");
        let record = project.tables["arenas"].values().next().expect("record");
        let spec = arenas::extract(&schema, record, 46);
        assert_eq!(spec.time_ticks, 60 * 16);
        assert_eq!(spec.places[0].to_x, 3);
    }

    #[test]
    fn malformed_ron_returns_a_clear_error_without_panicking() {
        let mut project = minimal_project_with_map();
        let error = import(
            &[ReoservFile {
                path: "config/Arenas.ron".into(),
                bytes: b"(".repeat(300),
            }],
            &mut project,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("deeply") || error.contains("expected") || error.contains("line"),
            "{error}"
        );
    }
}
