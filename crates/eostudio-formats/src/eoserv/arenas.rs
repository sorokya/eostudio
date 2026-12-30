//! EOSERV/etheos `arenas.ini` mapping.
//!
//! Sources: `../etheos/data/arenas.ini` (comments and format),
//! `../etheos/src/map.cpp:357-439` (`Map::LoadArena`: `<map>.enabled`, `.time`,
//! `.block`, `.spawns`), `../etheos/src/arena.cpp:27-104` (a round is held while
//! `occupants >= block`, spawns in groups of four from_x, from_y, to_x, to_y),
//! and eo-verity `server/src/tools/world/Arenas.cpp:392-472` (conversion and
//! the low-eight-bit tile storage).
//!
//! The source INI stays as a template under `passthrough/eoserv/`, so comments,
//! key order and unknown lines survive an import/export round trip.

use std::collections::{BTreeMap, BTreeSet};

use eostudio_core::keys::{Key, KeyAllocator};
use eostudio_core::project::Project;

use crate::arenas::{self, ArenaSpec, Place};
use crate::loss::{LossAction, LossEntry, LossReport};

use super::ini::IniDocument;
use super::{EoservError, EoservImportReport, ExportIds};

const FILE: &str = arenas::EOSERV_FILE;

#[derive(Debug, Clone, PartialEq, Eq)]
struct RawArena {
    map: i64,
    enabled: Option<(String, usize)>,
    time: Option<(String, usize)>,
    block: Option<(String, usize)>,
    spawns: Option<(String, usize)>,
}

fn eoserv_flag(text: &str) -> bool {
    let low = text.trim().to_ascii_lowercase();
    if matches!(low.as_str(), "yes" | "true" | "enabled") {
        return true;
    }
    let trimmed = low.trim_start();
    let mut chars = trimmed.chars().peekable();
    if matches!(chars.peek(), Some('+' | '-')) {
        chars.next();
    }
    let mut any_digit = false;
    let mut non_zero = false;
    for ch in chars {
        if !ch.is_ascii_digit() {
            break;
        }
        any_digit = true;
        if ch != '0' {
            non_zero = true;
        }
    }
    any_digit && non_zero
}

fn parse_number(
    text: &str,
    file: &str,
    line: usize,
    what: &str,
    warnings: &mut Vec<String>,
) -> i64 {
    let trimmed = text.trim();
    match trimmed.parse::<i64>() {
        Ok(value) => value,
        Err(_) => {
            warnings.push(format!(
                "{file}:{line}: {what} `{trimmed}` is not a whole number; 0 is used"
            ));
            0
        }
    }
}

fn parse_ini(doc: &IniDocument, warnings: &mut Vec<String>) -> BTreeMap<i64, RawArena> {
    let mut arenas: BTreeMap<i64, RawArena> = BTreeMap::new();
    for entry in doc.entries() {
        let key = entry.key().unwrap_or("");
        let value = entry.value().unwrap_or("");
        let Some((map_text, field)) = key.split_once('.') else {
            continue;
        };
        let Ok(map) = map_text.trim().parse::<i64>() else {
            continue;
        };
        if map <= 0 {
            continue;
        }
        if !matches!(field, "enabled" | "time" | "block" | "spawns") {
            continue;
        }
        let arena = arenas.entry(map).or_insert_with(|| RawArena {
            map,
            enabled: None,
            time: None,
            block: None,
            spawns: None,
        });
        let item = Some((value.to_owned(), entry.line));
        match field {
            "enabled" => arena.enabled = item,
            "time" => arena.time = item,
            "block" => arena.block = item,
            "spawns" => arena.spawns = item,
            _ => {}
        }
    }
    let _ = warnings;
    arenas
}

fn raw_to_spec(raw: &RawArena, warnings: &mut Vec<String>) -> Option<ArenaSpec> {
    let enabled = raw
        .enabled
        .as_ref()
        .is_some_and(|(value, _)| eoserv_flag(value));
    let time = match &raw.time {
        Some((value, line)) => parse_number(value, FILE, *line, "time", warnings),
        None => 0,
    };
    let fighters = match &raw.block {
        Some((value, line)) => parse_number(value, FILE, *line, "block", warnings),
        None => 0,
    };
    let mut places = Vec::new();
    if let Some((value, line)) = &raw.spawns {
        let pieces: Vec<&str> = if value.trim().is_empty() {
            Vec::new()
        } else {
            value.split(',').map(str::trim).collect()
        };
        if !pieces.len().is_multiple_of(4) {
            warnings.push(format!(
                "{FILE}:{line}: spawn list for map {} has {} number(s), not whole groups of 4 (from_x, from_y, to_x, to_y); the arena is skipped",
                raw.map,
                pieces.len()
            ));
            return None;
        }
        for chunk in pieces.chunks(4) {
            let mut coords = [0i64; 4];
            for (index, piece) in chunk.iter().enumerate() {
                let parsed = parse_number(piece, FILE, *line, "spawn tile", warnings);
                // EOSERV stores a spawn tile in an unsigned char: the low 8 bits.
                let wrapped = ((parsed % 256) + 256) % 256;
                coords[index] = arenas::clamp_tile(wrapped).0;
            }
            places.push(Place {
                from_x: coords[0],
                from_y: coords[1],
                to_x: coords[2],
                to_y: coords[3],
            });
        }
    }
    Some(ArenaSpec {
        map_id: raw.map,
        enabled,
        time_ticks: arenas::real_seconds_to_ticks(time),
        fighters,
        places,
    })
}

/// Imports `arenas.ini` records into the project's arenas table.
pub(crate) fn import(
    doc: &IniDocument,
    project: &mut Project,
    report: &mut EoservImportReport,
    policy: crate::ConflictPolicy,
) -> Result<(), EoservError> {
    if project.schema(arenas::TABLE).is_none() {
        return Err(EoservError::MissingSchema {
            table: arenas::TABLE.to_owned(),
        });
    }
    let warnings_before = report.warnings.len();
    let raw = parse_ini(doc, &mut report.warnings);
    let mut imported = Vec::new();
    for arena in raw.values() {
        if let Some(spec) = raw_to_spec(arena, &mut report.warnings) {
            imported.push((spec.map_id, spec));
        }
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
        FILE,
        &mut report.losses,
    );
    report.counts.insert(arenas::TABLE.to_owned(), count);
    // Warnings added here already name the file and line.
    let _ = warnings_before;
    Ok(())
}

fn baseline_entries(
    raw: &BTreeMap<i64, RawArena>,
    warnings: &mut Vec<String>,
) -> BTreeMap<String, String> {
    let mut baseline = BTreeMap::new();
    for (map, arena) in raw {
        if let Some((value, _)) = &arena.enabled {
            baseline.insert(
                format!("{map}.enabled"),
                if eoserv_flag(value) { "yes" } else { "no" }.to_owned(),
            );
        }
        if let Some((value, line)) = &arena.time {
            baseline.insert(
                format!("{map}.time"),
                parse_number(value, FILE, *line, "time", warnings).to_string(),
            );
        }
        if let Some((value, line)) = &arena.block {
            baseline.insert(
                format!("{map}.block"),
                parse_number(value, FILE, *line, "block", warnings).to_string(),
            );
        }
        if let Some((value, line)) = &arena.spawns {
            let pieces: Vec<&str> = if value.trim().is_empty() {
                Vec::new()
            } else {
                value.split(',').map(str::trim).collect()
            };
            if pieces.len().is_multiple_of(4) {
                let mut coords = Vec::with_capacity(pieces.len());
                for piece in pieces {
                    let parsed = parse_number(piece, FILE, *line, "spawn tile", warnings);
                    let wrapped = ((parsed % 256) + 256) % 256;
                    coords.push(arenas::clamp_tile(wrapped).0.to_string());
                }
                baseline.insert(format!("{map}.spawns"), coords.join(","));
            }
        }
    }
    baseline
}

fn managed_key(key: &str) -> bool {
    let Some((map, field)) = key.split_once('.') else {
        return false;
    };
    map.parse::<u32>().is_ok() && matches!(field, "enabled" | "time" | "block" | "spawns")
}

fn format_places(places: &[Place]) -> String {
    places
        .iter()
        .flat_map(|place| {
            [
                place.from_x.to_string(),
                place.from_y.to_string(),
                place.to_x.to_string(),
                place.to_y.to_string(),
            ]
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn desired_entries(
    project: &Project,
    baseline: Option<&BTreeMap<String, String>>,
    ids: &ExportIds,
    losses: &mut LossReport,
) -> Vec<(String, String)> {
    let mut rows: BTreeMap<i64, ArenaSpec> = BTreeMap::new();
    for (key, map_id, mut spec) in arenas::project_arenas(project) {
        if map_id <= 0 {
            let resolved = project.lock.table("maps").and_then(|lock| lock.id_of(&key));
            let _ = resolved;
            losses.push(LossEntry::new(
                "arena-no-map",
                LossAction::Dropped,
                FILE,
                arenas::TABLE,
                key.as_str(),
                "map",
                "the arena names no map and is left out of arenas.ini",
            ));
            continue;
        }
        if rows.contains_key(&map_id) {
            losses.push(LossEntry::new(
                "arena-map-twice",
                LossAction::Dropped,
                FILE,
                arenas::TABLE,
                key.as_str(),
                "map",
                format!("a second arena on map {map_id} is left out of arenas.ini"),
            ));
            continue;
        }
        let (seconds, rounded) = arenas::ticks_to_real_seconds(spec.time_ticks);
        if rounded {
            losses.push(
                LossEntry::new(
                    "time-rounded",
                    LossAction::Normalised,
                    FILE,
                    arenas::TABLE,
                    key.as_str(),
                    "time",
                    "EOSERV counts whole real seconds; the time between rounds is rounded",
                )
                .old(arenas::seconds_text(spec.time_ticks))
                .new_value(seconds.to_string()),
            );
        }
        let mut places = Vec::with_capacity(spec.places.len());
        let bounds = arenas::map_bounds_for_id(project, map_id);
        for place in spec.places {
            if let Some(bounds) = bounds {
                let from_ok = arenas::tile_in_bounds((place.from_x, place.from_y), bounds);
                let to_ok = arenas::tile_in_bounds((place.to_x, place.to_y), bounds);
                if !from_ok || !to_ok {
                    losses.push(
                        LossEntry::new(
                            "place-off-map",
                            LossAction::Dropped,
                            FILE,
                            arenas::TABLE,
                            key.as_str(),
                            "places",
                            format!(
                                "place ({},{}) to ({},{}) points outside map {map_id}; left out of arenas.ini",
                                place.from_x, place.from_y, place.to_x, place.to_y
                            ),
                        ),
                    );
                    continue;
                }
            }
            if places.len() == arenas::MAX_PLACES {
                losses.push(LossEntry::new(
                    "places-truncated",
                    LossAction::Dropped,
                    FILE,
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
        spec.time_ticks = seconds * arenas::TICKS_PER_SECOND;
        rows.insert(map_id, spec);
    }
    let mut desired = Vec::new();
    for (map_id, spec) in rows {
        let base = format!("{map_id}");
        let fields = [
            (
                "enabled",
                if spec.enabled { "yes" } else { "no" }.to_owned(),
            ),
            (
                "time",
                (spec.time_ticks / arenas::TICKS_PER_SECOND).to_string(),
            ),
            ("block", spec.fighters.to_string()),
            ("spawns", format_places(&spec.places)),
        ];
        for (name, value) in fields {
            desired.push((format!("{base}.{name}"), value));
        }
    }
    let _ = baseline;
    let _ = ids;
    desired
}

/// Exports the project's arenas as `arenas.ini`, keeping a source template's
/// comments, key order and formatting when one exists.
pub(crate) fn export(
    project: &Project,
    template: Option<&IniDocument>,
    ids: &ExportIds,
    losses: &mut LossReport,
) -> Result<Vec<u8>, EoservError> {
    if let Some(doc) = template {
        let mut warnings = Vec::new();
        let raw = parse_ini(doc, &mut warnings);
        let baseline = baseline_entries(&raw, &mut warnings);
        let driver = desired_entries(project, Some(&baseline), ids, losses);
        Ok(doc.render_updates(&driver, &baseline, &managed_key)?)
    } else {
        let driver = desired_entries(project, None, ids, losses);
        Ok(IniDocument::render_new(
            &[
                "Arena spawn information",
                "Format: id.enabled = yes|no, id.time = seconds, id.block = fighters, id.spawns = from_x,from_y, to_x,to_y, ...",
            ],
            &driver,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eoserv_flag_follows_the_etheos_parser() {
        assert!(eoserv_flag("yes"));
        assert!(eoserv_flag("TRUE"));
        assert!(eoserv_flag("enabled"));
        assert!(eoserv_flag(" 12"));
        assert!(!eoserv_flag("no"));
        assert!(!eoserv_flag("0"));
        assert!(!eoserv_flag(""));
    }
}
