//! Project validation (DESIGN.md D16, D17).
//!
//! The rules are deliberately schema- and role-driven: fields are located by
//! their schema roles and references, never by hard-coded field names. The
//! stable problem codes are documented in `docs/validation.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::drops::{effective_drop_rates, format_percent};
use crate::edit::RecordRef;
use crate::index::{FieldPath, RefIndex, Source};
use crate::keys::Key;
use crate::map_model::{
    MapDocument, entity_coord, entity_coord_triples, entity_layer_records, entity_refs, map_height,
    map_width, spec_attr_str, spec_i32_at, spec_variant,
};
use crate::project::Project;
use crate::record::owner_field_name;
use crate::record::refs::target_table;
use crate::record::{Record, RefValue, Value};
use crate::schema::{EO_CHAR_MAX, Field, FieldRef, FieldType, Role, Schema};

/// The stable code for a dangling numeric reference.
pub const DANGLING_REF: &str = "dangling-ref";
/// The stable code for the app's info hint that unresolved numbers can be
/// linked to their records (emitted by the Problems panel, not `validate`).
pub const LINKABLE_NUMBERS: &str = "linkable-numbers";
/// The stable code for an unknown EHF tag or tag argument.
pub const HELP_UNKNOWN_TAG: &str = "help-unknown-tag";
/// The stable code for an EHF link whose target page does not exist.
pub const HELP_BROKEN_LINK: &str = "help-broken-link";
/// The stable code for help text that cannot be encoded as Windows-1252.
pub const HELP_ENCODING: &str = "help-encoding";
/// The stable code for EDF string text that cannot be encoded as Windows-1252.
pub const STRING_ENCODING: &str = "string-encoding";
/// The stable code for a Word Filter entry split by an extra `:` delimiter.
pub const WORD_FILTER_DELIMITER: &str = "word-filter-delimiter";
/// The stable code for a formula expression that does not parse.
pub const FORMULA_UNREADABLE: &str = "formula-unreadable";
/// The stable code for a formula that names an unknown variable or function.
pub const FORMULA_UNKNOWN_NAME: &str = "formula-unknown-name";
/// The stable code for a known variable that this formula does not receive.
pub const FORMULA_UNEXPECTED_VARIABLE: &str = "formula-unexpected-variable";
/// The stable code for a missing referenced key.
pub const MISSING_REF: &str = "missing-ref";
/// The stable code for a reference whose target file could not be read.
pub const UNREADABLE_REF: &str = "unreadable-ref";
/// The stable code for a project file that could not be read or parsed.
pub const BROKEN_FILE: &str = "broken-file";
/// The stable code for saved frame layer files that no longer match the
/// flattened frame picture and will be removed on Save.
pub const STALE_LAYERS: &str = "stale-layers";
/// The stable code for a project file that still has Git conflict markers.
pub const MERGE_CONFLICT: &str = "merge-conflict";
/// The stable code for a value outside its schema bounds.
pub const VALUE_OUT_OF_BOUNDS: &str = "value-out-of-bounds";
/// The stable code for a value within its field's encoding capacity but
/// outside the game range declared by the schema bounds.
pub const VALUE_OUT_OF_RANGE: &str = "value-out-of-range";
/// The stable code for an integer stored where an enum name is expected, or
/// an enum name outside the enum definition.
pub const UNKNOWN_ENUM_VALUE: &str = "unknown-enum-value";
/// The stable code for a list outside its schema item bounds.
pub const LIST_SIZE: &str = "list-size";
/// The stable code for a warp source outside its own map.
pub const WARP_OFF_MAP: &str = "warp-off-map";
/// The stable code for a warp destination outside the destination map.
pub const WARP_TARGET_OFF_MAP: &str = "warp-target-off-map";
/// The stable code for a warp landing on a blocked (wall/spec) tile.
pub const WARP_TARGET_BLOCKED: &str = "warp-target-blocked";
/// The stable code for an NPC spawn outside its map.
pub const SPAWN_OFF_MAP: &str = "spawn-off-map";
/// The stable code for a sign outside its map.
pub const SIGN_OFF_MAP: &str = "sign-off-map";
/// The stable code for a chest outside its map.
pub const CHEST_OFF_MAP: &str = "chest-off-map";
/// The stable code for a layer or tile-spec tile outside its map.
pub const TILE_OFF_MAP: &str = "tile-off-map";
/// The stable code for an NPC behaviour type without a behaviour reference.
pub const BEHAVIOR_TARGET_MISSING: &str = "behavior-target-missing";
/// The stable code for a drop whose effective rate is lower than its stored rate.
pub const UNREACHABLE_DROP: &str = "unreachable-drop";
/// The stable code for an attached record whose owner does not exist.
pub const ORPHAN_ATTACHED: &str = "orphan-attached";
/// The stable code for a level value above the project's level cap.
pub const LEVEL_ABOVE_CAP: &str = "level-above-cap";
/// The stable code for a field or map tile naming a graphic that is not in
/// its graphics library.
pub const MISSING_GRAPHIC: &str = "missing-graphic";
/// The stable code for a graphics library that is absent from the project as
/// a whole, reported once per library as a warning instead of one error per
/// reference.
pub const MISSING_GRAPHICS_LIBRARY: &str = "missing-graphics-library";
/// The stable code for a coordinate triple pointing outside its map's bounds.
pub const COORD_OFF_MAP: &str = "coord-off-map";
/// The stable code for a map entity whose schema `requires` grid flag is missing.
pub const ENTITY_REQUIRES: &str = "entity-requires";
/// Two arena records claim the same map.
pub const ARENA_MAP_TWICE: &str = "arena-map-twice";
/// An arena place points outside its map.
pub const ARENA_PLACE_OFF_MAP: &str = "arena-place-off-map";
/// An arena place points at a wall tile.
pub const ARENA_PLACE_ON_WALL: &str = "arena-place-on-wall";
/// Two arena places share the same waiting tile.
pub const ARENA_WAITING_TILE_TWICE: &str = "arena-waiting-tile-twice";
/// An arena has no waiting-to-arena places.
pub const ARENA_NO_PLACES: &str = "arena-no-places";
/// A waiting tile is not an Arena tile on the map (information only).
pub const ARENA_WAITING_TILE_NOT_ARENA: &str = "arena-waiting-tile-not-arena";
/// An arena holds every round because its fighter count is 0 or below.
pub const ARENA_FIGHTERS_ZERO: &str = "arena-fighters-zero";
/// The stable code for a client drawing value outside -512..512.
pub const CLIENT_DRAWING_RANGE: &str = "client-drawing-range";
/// The stable code for an enabled effect layer without a bitmap.
pub const CLIENT_DRAWING_LAYER: &str = "client-drawing-layer";
/// The stable code for an effect frame count the sheet picture cannot provide.
pub const CLIENT_DRAWING_FRAMES: &str = "client-drawing-frames";
/// The stable code for files left in an old project's `passthrough/` folder
/// that EO Studio no longer imports or writes.
pub const UNUSED_PASSTHROUGH: &str = "unused-passthrough";

/// Every stable validation code, for documentation and consistency tests.
pub const CODE_NAMES: &[&str] = &[
    DANGLING_REF,
    LINKABLE_NUMBERS,
    MISSING_REF,
    UNREADABLE_REF,
    BROKEN_FILE,
    STALE_LAYERS,
    MERGE_CONFLICT,
    VALUE_OUT_OF_BOUNDS,
    VALUE_OUT_OF_RANGE,
    UNKNOWN_ENUM_VALUE,
    LIST_SIZE,
    WARP_OFF_MAP,
    WARP_TARGET_OFF_MAP,
    WARP_TARGET_BLOCKED,
    SPAWN_OFF_MAP,
    SIGN_OFF_MAP,
    CHEST_OFF_MAP,
    TILE_OFF_MAP,
    BEHAVIOR_TARGET_MISSING,
    UNREACHABLE_DROP,
    ORPHAN_ATTACHED,
    LEVEL_ABOVE_CAP,
    MISSING_GRAPHIC,
    MISSING_GRAPHICS_LIBRARY,
    COORD_OFF_MAP,
    ENTITY_REQUIRES,
    ARENA_MAP_TWICE,
    ARENA_PLACE_OFF_MAP,
    ARENA_PLACE_ON_WALL,
    ARENA_WAITING_TILE_TWICE,
    ARENA_NO_PLACES,
    ARENA_WAITING_TILE_NOT_ARENA,
    ARENA_FIGHTERS_ZERO,
    CLIENT_DRAWING_RANGE,
    CLIENT_DRAWING_LAYER,
    CLIENT_DRAWING_FRAMES,
    UNUSED_PASSTHROUGH,
    HELP_UNKNOWN_TAG,
    HELP_BROKEN_LINK,
    HELP_ENCODING,
    STRING_ENCODING,
    WORD_FILTER_DELIMITER,
    FORMULA_UNREADABLE,
    FORMULA_UNKNOWN_NAME,
];

/// The severity of a validation problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => f.write_str("error"),
            Self::Warning => f.write_str("warning"),
            Self::Info => f.write_str("info"),
        }
    }
}

/// Where a validation problem was found.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Location {
    /// A field path in a normal or standalone record.
    Record {
        table: String,
        key: Key,
        path: FieldPath,
    },
    /// A field path in an attached record.
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
        path: FieldPath,
    },
    /// A map entity, optionally at map coordinates.
    Map {
        key: Key,
        x: Option<i32>,
        y: Option<i32>,
        path: FieldPath,
    },
    /// A project file (reserved for file-level problems).
    File { path: String },
    /// One graphics entry (a frame group of one library), named by display
    /// title in the app rather than exposing raw ids or file names.
    Gfx { file: String, entry_id: u32 },
    /// A whole graphics library absent from the project, named by display
    /// name in the app rather than exposing the raw file stem.
    GfxLibrary { file: String },
    /// An Interface screen part (or the theme when `screen` is empty).
    Gui {
        screen: String,
        element: Option<String>,
    },
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Record { table, key, path } => {
                write!(f, "{table}/{key}")?;
                if !path.as_str().is_empty() {
                    write!(f, ".{path}")?;
                }
                Ok(())
            }
            Self::Attached {
                owner_table,
                owner_key,
                table,
                index,
                path,
            } => {
                write!(f, "{owner_table}/{owner_key}/{table}[{index}]")?;
                if !path.as_str().is_empty() {
                    write!(f, ".{path}")?;
                }
                Ok(())
            }
            Self::Map { key, x, y, path } => {
                write!(f, "maps/{key}")?;
                if let (Some(x), Some(y)) = (x, y) {
                    write!(f, " ({x},{y})")?;
                }
                if !path.as_str().is_empty() {
                    write!(f, " {path}")?;
                }
                Ok(())
            }
            Self::File { path } => f.write_str(path),
            Self::Gfx { .. } | Self::GfxLibrary { .. } => f.write_str("Graphics"),
            Self::Gui { screen, element } => {
                if screen.is_empty() {
                    f.write_str("Interface")?;
                } else {
                    f.write_str(screen)?;
                }
                if let Some(element) = element {
                    write!(f, ".{element}")?;
                }
                Ok(())
            }
        }
    }
}

/// One validation finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub severity: Severity,
    pub code: &'static str,
    pub location: Location,
    pub message: String,
}

/// Validates a project and returns problems in deterministic location order.
pub fn validate(project: &Project, _refs: &RefIndex) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut missing_libraries = BTreeSet::new();

    for broken in project.broken_files.values() {
        let location_path = match broken.line {
            Some(line) => format!("{}:{line}", broken.path),
            None => broken.path.clone(),
        };
        let (code, message) = if broken.merge_conflict {
            (MERGE_CONFLICT, "has a merge conflict".to_owned())
        } else {
            (BROKEN_FILE, broken.reason())
        };
        push(
            &mut problems,
            Severity::Error,
            code,
            Location::File {
                path: location_path,
            },
            message,
        );
    }

    // One finding per frame group (graphics entry), even when several of its
    // frames have saved layers that no longer match the flattened pictures.
    let mut stale_groups: BTreeMap<(String, u32), ()> = BTreeMap::new();
    for stale in &project.stale_gfx_layers {
        stale_groups.insert((stale.key.file.clone(), stale.key.entry_id), ());
    }
    for (file, entry_id) in stale_groups.into_keys() {
        push(
            &mut problems,
            Severity::Warning,
            STALE_LAYERS,
            Location::Gfx { file, entry_id },
            "the saved layers no longer fit the picture",
        );
    }

    for (table, records) in &project.tables {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        for (key, record) in records {
            let origin = Origin::Record {
                table: table.clone(),
                key: key.clone(),
            };
            validate_fields(
                project,
                schema,
                &origin,
                &schema.fields,
                record,
                &FieldPath::default(),
                &mut problems,
                &mut missing_libraries,
            );
        }
    }

    for (table, by_owner) in &project.attached {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        for (owner_key, records) in by_owner {
            for (record_index, record) in records.iter().enumerate() {
                let origin = Origin::Attached {
                    owner_table: attachment.table.clone(),
                    owner_key: owner_key.clone(),
                    table: table.clone(),
                    index: record_index,
                };
                validate_fields(
                    project,
                    schema,
                    &origin,
                    &schema.fields,
                    record,
                    &FieldPath::default(),
                    &mut problems,
                    &mut missing_libraries,
                );
            }
        }
    }

    validate_maps(project, &mut problems, &mut missing_libraries);
    validate_arenas(project, &mut problems);
    validate_unreachable_drops(project, &mut problems);
    validate_orphan_attached(project, &mut problems);
    validate_help_pages(project, &mut problems);
    validate_string_tables(project, &mut problems);
    validate_formulas(project, &mut problems);
    validate_quests(project, &mut problems);
    validate_client_drawing(project, &mut problems, &mut missing_libraries);
    validate_unused_passthrough(project, &mut problems);
    push_missing_library_warnings(project, &missing_libraries, &mut problems);

    sort_problems(&mut problems);
    problems
}

/// One warning for an old project whose `passthrough/` folder still holds files
/// (for example everything a 0.1.0 import copied).
fn validate_unused_passthrough(project: &Project, problems: &mut Vec<Problem>) {
    let names: BTreeSet<String> = project.legacy_passthrough.clone();
    if names.is_empty() {
        return;
    }
    let count = names.len();
    let noun = if count == 1 { "file" } else { "files" };
    let listed: Vec<&str> = names.iter().take(20).map(String::as_str).collect();
    let mut message = format!(
        "This project holds {count} {noun} that EO Studio no longer uses. Files: {}",
        listed.join(", ")
    );
    if count > listed.len() {
        message.push_str(&format!(" and {} more", count - listed.len()));
    }
    message.push_str(
        ". Delete them from the passthrough folder; if the project came from a server folder, \
         look for account databases and settings first; if they were committed, they are still \
         in the Git history.",
    );
    push(
        problems,
        Severity::Warning,
        UNUSED_PASSTHROUGH,
        Location::File {
            path: crate::project::PASSTHROUGH_DIR.to_owned(),
        },
        message,
    );
}

/// Adds one warning per absent graphics library, in deterministic library order.
fn push_missing_library_warnings(
    project: &Project,
    missing_libraries: &BTreeSet<String>,
    problems: &mut Vec<Problem>,
) {
    for file in missing_libraries {
        push(
            problems,
            Severity::Warning,
            MISSING_GRAPHICS_LIBRARY,
            Location::GfxLibrary { file: file.clone() },
            format!(
                "The graphics library {} is not in this project, so its graphics cannot be checked",
                project.gfx_display_name(file)
            ),
        );
    }
}

/// The EHF tags the 0.3.29K client understands.
/// Source: eo-verity client/game-0.3.29k/Ctrl_help.cpp:112-173.
const HELP_TAGS: [&str; 5] = ["title", "bold", "newline", "normal", "link"];

/// Validates EHF help pages stored as `help/*.txt` under `client/`: unknown
/// tags and tag arguments, links to missing pages and characters that cannot
/// be exported as Windows-1252.
fn validate_help_pages(project: &Project, problems: &mut Vec<Problem>) {
    let mut pages: BTreeSet<String> = BTreeSet::new();
    for relative in project.client_files.keys() {
        if let Some(rest) = relative.strip_prefix("help/")
            && let Some(stem) = rest.strip_suffix(".txt")
        {
            pages.insert(stem.to_owned());
        }
    }
    for (relative, bytes) in &project.client_files {
        let Some(rest) = relative.strip_prefix("help/") else {
            continue;
        };
        if !rest.ends_with(".txt") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            problems.push(Problem {
                severity: Severity::Error,
                code: HELP_UNKNOWN_TAG,
                location: Location::File {
                    path: format!("client/{relative}"),
                },
                message: "help page is not valid UTF-8".to_owned(),
            });
            continue;
        };
        for (index, raw_line) in text.split('\n').enumerate() {
            let line_number = index + 1;
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            let location = Location::File {
                path: format!("client/{relative}:{line_number}"),
            };
            if let Err(error) = crate::text::encode_cp1252(line) {
                problems.push(Problem {
                    severity: Severity::Error,
                    code: HELP_ENCODING,
                    location: location.clone(),
                    message: error.to_string(),
                });
            }
            // Lines without a tag are ignored by the client; validate tags the
            // client would actually read (Ctrl_help.cpp:120-164).
            let Some(open) = line.find('<') else {
                continue;
            };
            let Some(close_relative) = line[open..].find('>') else {
                continue;
            };
            let close = open + close_relative;
            let tag = &line[open + 1..close];
            let (name, argument) = match tag.split_once(' ') {
                Some((name, rest)) => (name, Some(rest)),
                None => (tag, None),
            };
            if !HELP_TAGS.contains(&name) {
                problems.push(Problem {
                    severity: Severity::Warning,
                    code: HELP_UNKNOWN_TAG,
                    location,
                    message: format!("unknown EHF tag `{name}` (the 0.3.29K client ignores it)"),
                });
                continue;
            }
            if name == "link" {
                let target = argument.unwrap_or("").trim();
                if target.is_empty() || !pages.contains(target) {
                    problems.push(Problem {
                        severity: Severity::Warning,
                        code: HELP_BROKEN_LINK,
                        location,
                        message: if target.is_empty() {
                            "link tag has no target page".to_owned()
                        } else {
                            format!("link target `{target}` has no help page")
                        },
                    });
                }
            } else if let Some(argument) = argument
                && argument != "noicon"
                && !(name == "newline" && argument.is_empty())
            {
                problems.push(Problem {
                    severity: Severity::Warning,
                    code: HELP_UNKNOWN_TAG,
                    location,
                    message: format!(
                        "unknown EHF tag argument `{argument}` in <{tag}> (expected `noicon`)"
                    ),
                });
            }
        }
    }
}

/// Validates the stored EDF string tables under `client/strings/` against the
/// character set the 0.3.29K client can load. Borland's `TStringList` reads
/// files in the system ANSI code page (Windows-1252 on the English client;
/// eo-verity client/game-0.3.29k/Ctrl_credits.cpp:70-100,
/// Stringunit.cpp:46-120), and the EDF byte scramblers do not change the
/// character set. Word Filter (`layout = "list"`) entries are
/// separated by the schema delimiter (`Packetcontrols.cpp:52-83`), so an empty
/// token means an entry contained a stray `:` when it was edited by hand.
fn validate_string_tables(project: &Project, problems: &mut Vec<Problem>) {
    for table in &project.string_schema.tables {
        if table.is_derived() {
            continue;
        }
        let relative = format!("strings/{}.toml", table.file);
        let Some(bytes) = project.client_files.get(&relative) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        #[derive(Deserialize)]
        struct StoredStringTable {
            lines: Vec<String>,
        }
        let Ok(stored) = toml::from_str::<StoredStringTable>(text) else {
            continue;
        };
        for (index, line) in stored.lines.iter().enumerate() {
            let line_number = index + 1;
            let location = Location::File {
                path: format!("client/{relative}:{line_number}"),
            };
            if let Some(ch) = crate::text::cp1252_unencodable(line) {
                let shown = if ch.is_control() {
                    "a control character".to_owned()
                } else {
                    format!("'{ch}'")
                };
                problems.push(Problem {
                    severity: Severity::Error,
                    code: STRING_ENCODING,
                    location: location.clone(),
                    message: format!(
                        "line {line_number} contains {shown}, which the game can't display; use characters from the game's character set"
                    ),
                });
            }
            if line.contains(['\r', '\n']) {
                problems.push(Problem {
                    severity: Severity::Error,
                    code: STRING_ENCODING,
                    location: location.clone(),
                    message: format!(
                        "line {line_number} contains a line break; each text entry must be one line"
                    ),
                });
            }
            if let crate::schema::StringLayout::List { delimiter } = table.layout
                && !line.is_empty()
            {
                let mut tokens: Vec<&str> = line.split(delimiter).collect();
                if line.ends_with(delimiter) {
                    tokens.pop();
                }
                if tokens.iter().any(|token| token.is_empty()) {
                    problems.push(Problem {
                        severity: Severity::Error,
                        code: WORD_FILTER_DELIMITER,
                        location: location.clone(),
                        message: format!(
                            "word filter entry is empty because a '{delimiter}' splits words; each entry must be one word"
                        ),
                    });
                } else if !line.ends_with(delimiter) {
                    problems.push(Problem {
                        severity: Severity::Error,
                        code: WORD_FILTER_DELIMITER,
                        location,
                        message: format!(
                            "word filter entry is missing its '{delimiter}' terminator"
                        ),
                    });
                }
            }
        }
    }
}

/// Checks every project formula expression for syntax errors and unknown
/// variables or functions (`formulas.toml`).
fn validate_formulas(project: &Project, problems: &mut Vec<Problem>) {
    for (field, _) in project.formulas.items() {
        let Some(source) = project.formulas.get(&field) else {
            continue;
        };
        for issue in crate::formulas::check_expression_for(&field, source) {
            let (severity, code) = match issue.kind {
                crate::formulas::FormulaDiagnosticKind::Syntax => {
                    (Severity::Error, FORMULA_UNREADABLE)
                }
                crate::formulas::FormulaDiagnosticKind::UnknownVariable
                | crate::formulas::FormulaDiagnosticKind::UnknownFunction => {
                    (Severity::Error, FORMULA_UNKNOWN_NAME)
                }
                crate::formulas::FormulaDiagnosticKind::UnexpectedVariable => {
                    (Severity::Warning, FORMULA_UNEXPECTED_VARIABLE)
                }
            };
            let message = match issue.kind {
                crate::formulas::FormulaDiagnosticKind::Syntax => {
                    format!("cannot be read: {}", issue.message)
                }
                crate::formulas::FormulaDiagnosticKind::UnknownVariable
                | crate::formulas::FormulaDiagnosticKind::UnknownFunction
                | crate::formulas::FormulaDiagnosticKind::UnexpectedVariable => issue.message,
            };
            problems.push(Problem {
                severity,
                code,
                location: Location::File {
                    path: format!("formulas.toml:{field}"),
                },
                message,
            });
        }
    }
}

/// Runs the quest language analysis for every quest source and reports each
/// diagnostic at `quests/<key>.<extension>:<line>`, plus missing symbolic references.
/// Checks the editable client drawing values: position range and effect
/// layers that are enabled when the project's `gfx024` has no such picture.
fn validate_client_drawing(
    project: &Project,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    let tables = &project.client_tables;
    for entry in tables.walk_entries() {
        let place = entry_label(&entry);
        for field in &entry.fields {
            if !crate::client_tables::ClientTables::position_field_key(&field.key) {
                continue;
            }
            let Some(value) = field.value.as_i64() else {
                continue;
            };
            if !(-512..=512).contains(&value) {
                push(
                    problems,
                    Severity::Error,
                    CLIENT_DRAWING_RANGE,
                    Location::File {
                        path: crate::client_tables::CLIENT_TABLES_FILE.to_owned(),
                    },
                    format!(
                        "{place}: {} is {value}, outside -512..512 pixels",
                        field_label_name(&field.key)
                    ),
                );
            }
        }
    }
    let gfx_exists = project.graphics.files.contains_key("gfx024");
    let mut any_layer = false;
    for effect in &tables.effects {
        let layers = [
            (effect.behind, "Behind", 0u32),
            (effect.blend, "Blended", 1),
            (effect.front, "Front", 2),
        ];
        if !layers.iter().any(|(on, ..)| *on) {
            continue;
        }
        any_layer = true;
        if !gfx_exists {
            continue;
        }
        let graphic = i64::from(effect.id);
        let Some(ids) = crate::gfx_ids::spell_effect_layers(graphic) else {
            continue;
        };
        for (enabled, label, offset) in layers {
            if !enabled {
                continue;
            }
            let resource = ids[offset as usize];
            let exists = project
                .graphics
                .files
                .get("gfx024")
                .is_some_and(|gfx| gfx.bitmaps.contains_key(&resource));
            if !exists {
                push(
                    problems,
                    Severity::Error,
                    CLIENT_DRAWING_LAYER,
                    Location::File {
                        path: crate::client_tables::CLIENT_TABLES_FILE.to_owned(),
                    },
                    format!(
                        "Spell effect {}: {label} layer is on but gfx024 has no picture {resource}",
                        effect.id
                    ),
                );
            }
        }
    }
    if !gfx_exists && any_layer && !project.graphics.files.is_empty() {
        missing_libraries.insert("gfx024".to_owned());
    }
}

fn field_label_name(key: &str) -> String {
    match key {
        "x" => "X".to_owned(),
        "y" => "Y".to_owned(),
        "attack_x" => "Attack X".to_owned(),
        "attack_y" => "Attack Y".to_owned(),
        "name_height" => "Name Height".to_owned(),
        other => other.replace('_', " "),
    }
}

fn entry_label(entry: &crate::client_tables::WalkEntry) -> String {
    use crate::client_tables::ClientGroup;
    match entry.group {
        ClientGroup::Npc => format!("NPC graphic {}", entry.key),
        ClientGroup::Effect => format!("Spell effect {}", entry.key),
        ClientGroup::Weapon => format!("Weapon graphic {}", entry.key),
        ClientGroup::Hat => format!("Hat graphic {}", entry.key),
        ClientGroup::Shield => format!("Shield graphic {}", entry.key),
        ClientGroup::Skin => format!("Skin {}", entry.key),
        ClientGroup::Pose | ClientGroup::Screen => {
            format!("Character pose {}", entry.key.replace('.', " "))
        }
        ClientGroup::Place => {
            format!("Place {}", entry.key.replace('_', " "))
        }
        ClientGroup::Constant => {
            format!("Constant {}", entry.key.replace('_', " "))
        }
        ClientGroup::Gold => format!("Gold pile {}", entry.key),
    }
}

/// Checks effect frames against the actual picture dimensions. The caller
/// supplies `size_of(file, resource)` (for example the app's bitmap source);
/// resources with no size are skipped because the missing-layer / missing
/// library checks cover them.
pub fn validate_client_drawing_pictures(
    project: &Project,
    size_of: impl Fn(&str, u32) -> Option<(u32, u32)>,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let tables = &project.client_tables;
    let split = tables.constant(crate::client_tables::ClientConstant::EffectFrameSplitWidth);
    let split = u32::try_from(split.max(0)).unwrap_or(0);
    for effect in &tables.effects {
        if effect.frames == 0 {
            push(
                &mut problems,
                Severity::Error,
                CLIENT_DRAWING_FRAMES,
                Location::File {
                    path: crate::client_tables::CLIENT_TABLES_FILE.to_owned(),
                },
                format!("Spell effect {}: frames must be at least 1", effect.id),
            );
            continue;
        }
        let layers = [
            (effect.behind, "Behind", 0usize),
            (effect.blend, "Blended", 1),
            (effect.front, "Front", 2),
        ];
        let Some(ids) = crate::gfx_ids::spell_effect_layers(i64::from(effect.id)) else {
            continue;
        };
        for (enabled, label, offset) in layers {
            if !enabled {
                continue;
            }
            let resource = ids[offset];
            let Some((width, _height)) = size_of("gfx024", resource) else {
                continue;
            };
            let reason = if effect.frames > 1 && width <= split {
                Some(format!(
                    "a {width} px sheet is not wider than {split} px and has only one frame"
                ))
            } else if width > split && width % effect.frames != 0 {
                Some(format!(
                    "a {width} px sheet does not divide evenly into {} frames",
                    effect.frames
                ))
            } else if width > split && width / effect.frames == 0 {
                Some(format!(
                    "a {width} px sheet has no room for {} frames",
                    effect.frames
                ))
            } else {
                None
            };
            if let Some(reason) = reason {
                push(
                    &mut problems,
                    Severity::Error,
                    CLIENT_DRAWING_FRAMES,
                    Location::File {
                        path: crate::client_tables::CLIENT_TABLES_FILE.to_owned(),
                    },
                    format!(
                        "Spell effect {}: {label} layer picture {resource} does not have {} frames: {reason}",
                        effect.id, effect.frames
                    ),
                );
            }
        }
    }
    sort_problems(&mut problems);
    problems
}

fn validate_quests(project: &Project, problems: &mut Vec<Problem>) {
    let mut keys: Vec<&Key> = project.quests.keys().collect();
    keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
    for key in keys {
        validate_quest(project, key, problems);
    }
}

/// Validates one quest source (full and incremental validation share this).
fn validate_quest(project: &Project, key: &Key, problems: &mut Vec<Problem>) {
    let Some(source) = project.quests.get(key) else {
        return;
    };
    let dialect = crate::quest::language_dialect(source.dialect);
    let env = project.quest_env();
    let parsed = eostudio_quest::parse(&source.text, dialect);
    let analysis =
        eostudio_quest::analyze_parsed(parsed, eostudio_quest::QuestEnv::catalog(&env), Some(&env));
    let file = format!("quests/{key}.{}", source.dialect.extension());
    for diagnostic in &analysis.diagnostics {
        let severity = match diagnostic.severity {
            eostudio_quest::Severity::Error => Severity::Error,
            eostudio_quest::Severity::Warning => Severity::Warning,
            eostudio_quest::Severity::Info => Severity::Info,
        };
        problems.push(Problem {
            severity,
            code: diagnostic.code.as_str(),
            location: Location::File {
                path: format!("{file}:{}", diagnostic.line),
            },
            message: diagnostic.message.clone(),
        });
    }
    for site in crate::quest::quest_reference_sites_parsed(&analysis.parsed) {
        let table = crate::quest::table_for_ref_kind(site.reference.kind);
        let exists = Key::new(site.reference.key.clone())
            .ok()
            .is_some_and(|target| target_exists(project, table, &target));
        if !exists {
            problems.push(Problem {
                severity: Severity::Error,
                code: MISSING_REF,
                location: Location::File {
                    path: format!("{file}:{}", site.line),
                },
                message: format!(
                    "`{table}` record `{}` does not exist (referenced in state '{}')",
                    site.reference.key, site.state
                ),
            });
        }
    }
}

pub fn sort_problems(problems: &mut [Problem]) {
    problems.sort_by(|left, right| {
        left.location
            .cmp(&right.location)
            .then_with(|| left.severity.cmp(&right.severity))
            .then_with(|| left.code.cmp(right.code))
            .then_with(|| left.message.cmp(&right.message))
    });
}

/// The result of an incremental validation pass after one or more record or map edits.
///
/// `records` lists every record/map whose record-local, reference, attached and map entries
/// may have changed. Feed this to [`apply_incremental`] to update a stored problem list
/// without re-validating the whole project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncrementalValidation {
    /// Records (and `maps` entries) whose scoped problems must be replaced.
    pub records: Vec<RecordRef>,
    /// Current problems for the affected records, in canonical order.
    pub problems: Vec<Problem>,
}

/// The record/map a problem belongs to, used to replace per-record entries in a panel.
pub fn problem_record(problem: &Problem) -> Option<RecordRef> {
    match &problem.location {
        Location::Record { table, key, .. } => Some(RecordRef::new(table.clone(), key.clone())),
        Location::Attached {
            owner_table,
            owner_key,
            ..
        } => Some(RecordRef::new(owner_table.clone(), owner_key.clone())),
        Location::Map { key, .. } => Some(RecordRef::new("maps".to_owned(), key.clone())),
        Location::File { .. }
        | Location::Gfx { .. }
        | Location::GfxLibrary { .. }
        | Location::Gui { .. } => None,
    }
}

/// Replaces the stored entries covered by `update` with the freshly validated ones.
pub fn apply_incremental(problems: &mut Vec<Problem>, update: &IncrementalValidation) {
    let records: BTreeSet<RecordRef> = update.records.iter().cloned().collect();
    problems.retain(|problem| {
        if let Some(record) = problem_record(problem)
            && records.contains(&record)
        {
            return false;
        }
        true
    });
    problems.extend(update.problems.iter().cloned());
    sort_problems(problems);
    problems.dedup();
}

/// Re-validates only the rules affected by edits to `changed` records/maps.
///
/// Record-local rules run for the edited records and for records whose references point at
/// an edited or renamed key (found through `refs`); attached records owned by an edited
/// record and map entries referencing an edited map are included, and problems are keyed by
/// record so a panel can replace just those entries.
pub fn validate_incremental(
    project: &Project,
    refs: &RefIndex,
    changed: &[RecordRef],
) -> IncrementalValidation {
    let initial: Vec<RecordRef> = changed.to_vec();
    let mut affected: BTreeSet<RecordRef> = initial.iter().cloned().collect();

    for change in &initial {
        // Anything that references the edited key may have gained or lost a missing/dangling
        // reference problem.
        let inbound: Vec<Source> = refs
            .refs_to(&change.table, &change.key)
            .iter()
            .map(|site| site.source.clone())
            .collect();
        for source in inbound {
            match source {
                Source::Record { table, key } => {
                    affected.insert(RecordRef::new(table, key));
                }
                Source::Attached {
                    owner_table,
                    owner_key,
                    ..
                } => {
                    affected.insert(RecordRef::new(owner_table, owner_key));
                }
                Source::Map { key, .. } => {
                    affected.insert(RecordRef::new("maps".to_owned(), key));
                }
                Source::Quest { key } => {
                    affected.insert(RecordRef::new("quests".to_owned(), key));
                }
            }
        }

        // A changed owner key can change whether attached records stored with it, or
        // standalone records of an attached table owned by it, are orphans.
        for schema in project.schemas.values() {
            let Some(attachment) = &schema.attach_to else {
                continue;
            };
            if attachment.table != change.table {
                continue;
            }
            if let Some(standalone) = project.tables.get(&schema.table) {
                let owner_field = owner_field_name(schema);
                for (record_key, record) in standalone {
                    let owner_key = owner_field
                        .and_then(|name| match record.get(name) {
                            Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| record_key.clone());
                    if owner_key == change.key {
                        affected.insert(RecordRef::new(schema.table.clone(), record_key.clone()));
                    }
                }
            }
        }
    }

    let affected_records: Vec<RecordRef> = affected.iter().cloned().collect();
    let mut problems = Vec::new();
    for target in &affected_records {
        validate_record_target(project, target, &mut problems);
    }
    sort_problems(&mut problems);
    problems.dedup();
    IncrementalValidation {
        records: affected_records,
        problems,
    }
}

/// Convenience wrapper around [`validate_incremental`] returning only the fresh problems.
pub fn validate_records(project: &Project, refs: &RefIndex, changed: &[RecordRef]) -> Vec<Problem> {
    validate_incremental(project, refs, changed).problems
}

fn validate_record_target(project: &Project, target: &RecordRef, problems: &mut Vec<Problem>) {
    let mut missing_libraries = BTreeSet::new();
    if target.table == "maps" {
        if let (Some(map), Some(schema)) =
            (project.map_documents.get(&target.key), project.map_schema())
        {
            validate_map(
                project,
                schema,
                &target.key,
                map,
                problems,
                &mut missing_libraries,
            );
        }
        return;
    }
    if target.table == "quests" {
        validate_quest(project, &target.key, problems);
        return;
    }
    if let Some(record) = project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key))
        && let Some(schema) = project.schema(&target.table)
    {
        let origin = Origin::Record {
            table: target.table.clone(),
            key: target.key.clone(),
        };
        validate_fields(
            project,
            schema,
            &origin,
            &schema.fields,
            record,
            &FieldPath::default(),
            problems,
            &mut missing_libraries,
        );
        if schema.attach_to.is_some() {
            validate_orphan_standalone_record(
                project,
                schema,
                &target.table,
                &target.key,
                record,
                problems,
            );
        }
    }

    let attachments: Vec<Schema> = project
        .schemas
        .values()
        .filter(|schema| {
            schema
                .attach_to
                .as_ref()
                .is_some_and(|attachment| attachment.table == target.table)
        })
        .cloned()
        .collect();
    for schema in attachments {
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        let records = project
            .attached
            .get(&schema.table)
            .and_then(|by_owner| by_owner.get(&target.key));
        let Some(records) = records else {
            continue;
        };
        for (record_index, record) in records.iter().enumerate() {
            let origin = Origin::Attached {
                owner_table: attachment.table.clone(),
                owner_key: target.key.clone(),
                table: schema.table.clone(),
                index: record_index,
            };
            validate_fields(
                project,
                &schema,
                &origin,
                &schema.fields,
                record,
                &FieldPath::default(),
                problems,
                &mut missing_libraries,
            );
        }
        validate_unreachable_drops_for_owner(
            project,
            &schema,
            attachment,
            &target.key,
            records,
            problems,
        );
        let owner_exists = project
            .tables
            .get(&attachment.table)
            .is_some_and(|owners| owners.contains_key(&target.key));
        if !owner_exists {
            for index in 0..records.len() {
                let location = Origin::Attached {
                    owner_table: attachment.table.clone(),
                    owner_key: target.key.clone(),
                    table: schema.table.clone(),
                    index,
                }
                .location(&FieldPath::default());
                push(
                    problems,
                    Severity::Warning,
                    ORPHAN_ATTACHED,
                    location,
                    format!(
                        "attached record has no owner `{}` in `{}` table",
                        target.key, attachment.table
                    ),
                );
            }
        }
    }
    // Missing-library warnings are project-wide and not tied to one record;
    // the full validation owns them so incremental edits do not repeat them.
}

#[derive(Debug, Clone)]
enum Origin {
    Record {
        table: String,
        key: Key,
    },
    Attached {
        owner_table: String,
        owner_key: Key,
        table: String,
        index: usize,
    },
}

impl Origin {
    fn location(&self, path: &FieldPath) -> Location {
        match self {
            Self::Record { table, key } => Location::Record {
                table: table.clone(),
                key: key.clone(),
                path: path.clone(),
            },
            Self::Attached {
                owner_table,
                owner_key,
                table,
                index,
            } => Location::Attached {
                owner_table: owner_table.clone(),
                owner_key: owner_key.clone(),
                table: table.clone(),
                index: *index,
                path: path.clone(),
            },
        }
    }
}

fn push(
    problems: &mut Vec<Problem>,
    severity: Severity,
    code: &'static str,
    location: Location,
    message: impl Into<String>,
) {
    problems.push(Problem {
        severity,
        code,
        location,
        message: message.into(),
    });
}

#[allow(clippy::too_many_arguments)]
fn validate_fields(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    fields: &[Field],
    record: &Record,
    prefix: &FieldPath,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    for field in fields {
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = prefix.field(&field.name);
        let presentation = field.presentation_for(record);
        for role in &presentation.roles {
            match role {
                Role::Graphic(Some(file)) => validate_graphic_field(
                    project,
                    origin,
                    field,
                    &presentation,
                    &path,
                    value,
                    file,
                    problems,
                    missing_libraries,
                ),
                Role::DollGraphic => validate_doll_graphic(
                    project,
                    schema,
                    origin,
                    field,
                    &presentation,
                    &path,
                    value,
                    record,
                    problems,
                    missing_libraries,
                ),
                _ => {}
            }
        }
        if let (Value::Int(number), FieldType::Int { min, max }) = (value, &field.ty) {
            // Per-case `min`/`max` override the field's base game range for
            // presentation and validation only; the encoding capacity still
            // comes from the layouts.
            let resolved_min = presentation.min.unwrap_or(*min);
            let resolved_max = presentation.max.unwrap_or(*max);
            let (min, max) = (&resolved_min, &resolved_max);
            let (capacity_min, capacity_max) = schema
                .int_storage_capacity(path.as_str())
                .unwrap_or((*min, *max));
            if is_level_field(field) {
                let max_level = i64::from(project.formulas.max_level);
                if *number < capacity_min || *number > capacity_max {
                    if *number > capacity_max {
                        let cap = max_level.min(capacity_max);
                        push(
                            problems,
                            Severity::Error,
                            LEVEL_ABOVE_CAP,
                            origin.location(&path),
                            level_cap_message(*number, cap, max_level, capacity_max),
                        );
                    } else {
                        push(
                            problems,
                            Severity::Error,
                            VALUE_OUT_OF_BOUNDS,
                            origin.location(&path),
                            format!(
                                "value {number} is outside the encoding capacity \
                                 {capacity_min}..={capacity_max}"
                            ),
                        );
                    }
                    continue;
                }
                if *number < *min || *number > *max {
                    push_out_of_range(problems, origin, &path, field, *number, *min, *max);
                    continue;
                }
                if *number > max_level {
                    let cap = max_level.min(capacity_max);
                    push(
                        problems,
                        Severity::Error,
                        LEVEL_ABOVE_CAP,
                        origin.location(&path),
                        level_cap_message(*number, cap, max_level, capacity_max),
                    );
                    continue;
                }
            } else {
                validate_int_bounds(
                    problems,
                    schema,
                    origin,
                    &path,
                    Some(field),
                    *number,
                    *min,
                    *max,
                );
            }
            if field.reference.is_some() {
                let target = target_table(field, fields, schema, record);
                validate_reference(
                    project,
                    schema,
                    origin,
                    Some(field),
                    target,
                    value,
                    &path,
                    problems,
                );
            }
            continue;
        }
        if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
            let target = target_table(field, fields, schema, record);
            validate_reference(
                project,
                schema,
                origin,
                Some(field),
                target,
                value,
                &path,
                problems,
            );
            continue;
        }
        if let (
            FieldType::List {
                item,
                min_items,
                max_items,
            },
            Some(FieldRef::Table(table)),
        ) = (&field.ty, &field.element_reference)
            && matches!(item.as_ref(), FieldType::Int { .. })
        {
            if let Value::List(values) = value {
                if values.len() < *min_items as usize || values.len() > *max_items as usize {
                    push(
                        problems,
                        Severity::Error,
                        LIST_SIZE,
                        origin.location(&path),
                        format!(
                            "list has {} item(s), outside {min_items}..={max_items}",
                            values.len()
                        ),
                    );
                }
                for (index, element) in values.iter().enumerate() {
                    validate_reference(
                        project,
                        schema,
                        origin,
                        None,
                        Some(table.as_str()),
                        element,
                        &path.index(index),
                        problems,
                    );
                }
            }
            continue;
        }
        validate_type_value(
            project,
            schema,
            origin,
            &field.ty,
            value,
            &path,
            problems,
            missing_libraries,
        );
    }
    if prefix.as_str().is_empty() {
        validate_coord_triples(project, schema, origin, record, problems);
    }
}

/// Warns when a record's map/x/y coordinate triple points outside the
/// referenced map's bounds. The triple and its roles come from the schema
/// (`Schema::coord_triples`), including roles set by a matching case.
fn validate_coord_triples(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    record: &Record,
    problems: &mut Vec<Problem>,
) {
    for triple in schema.coord_triples(record) {
        let Some(map_value) = record.get(&triple.map.name) else {
            continue;
        };
        let Some(table) = coord_reference_table(schema, triple.map, record) else {
            continue;
        };
        if table != "maps" {
            continue;
        }
        let Some(map_key) = resolve_ref_key(project, &table, map_value) else {
            continue;
        };
        let Some(map) = project.map_documents.get(&map_key) else {
            continue;
        };
        let Some(map_schema) = project.map_schema() else {
            continue;
        };
        let x = record_int(record, &triple.x.name).unwrap_or(0);
        let y = record_int(record, &triple.y.name).unwrap_or(0);
        if !map_in_bounds(map_schema, map, x as i32, y as i32) {
            let path = FieldPath::new(triple.map.name.clone());
            push(
                problems,
                Severity::Warning,
                COORD_OFF_MAP,
                origin.location(&path),
                format!(
                    "coordinate ({x},{y}) is outside `{map_key}` bounds 0..={}, 0..={}",
                    map_width(map, map_schema),
                    map_height(map, map_schema)
                ),
            );
        }
    }
}

fn coord_reference_table(schema: &Schema, field: &Field, record: &Record) -> Option<String> {
    let presentation = field.presentation_for(record);
    match presentation.reference? {
        FieldRef::Table(table) => Some(table),
        FieldRef::Polymorphic { by, map } => {
            let by_field = schema.field(&by)?;
            let FieldType::Enum { name } = &by_field.ty else {
                return None;
            };
            let variant = match record.get(&by)? {
                Value::Enum(variant) => variant.clone(),
                Value::Int(value) => schema.enum_def(name)?.variant(*value)?.to_owned(),
                _ => return None,
            };
            map.get(&variant).cloned()
        }
    }
}

fn resolve_ref_key(project: &Project, table: &str, value: &Value) -> Option<Key> {
    match value {
        Value::Ref(RefValue::Key(key)) => Some(key.clone()),
        Value::Ref(RefValue::Dangling(id)) => project.lock.table(table)?.key_of(*id).cloned(),
        Value::Int(id) if *id > 0 => {
            let id = u32::try_from(*id).ok()?;
            project.lock.table(table)?.key_of(id).cloned()
        }
        _ => None,
    }
}

fn record_int(record: &Record, name: &str) -> Option<i64> {
    match record.get(name)? {
        Value::Int(value) => Some(*value),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_reference(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    field: Option<&Field>,
    target: Option<&str>,
    value: &Value,
    path: &FieldPath,
    problems: &mut Vec<Problem>,
) {
    // Quest NPC behaviour ids are free numeric values used by quest rules; a
    // quest starts when a rule talks to an NPC whose behaviour id equals the
    // quest id, and other quest NPCs can carry any id referenced by a rule.
    // Only a `None`/0 behaviour id is reported (behavior-target-missing).
    let quest_behavior =
        field.is_some_and(|field| crate::quest::is_quest_behavior(&field.roles, target));
    if quest_behavior && matches!(value, Value::Ref(RefValue::Dangling(_) | RefValue::Key(_))) {
        return;
    }
    match value {
        Value::Ref(RefValue::Dangling(id)) => {
            let target_note = target.map_or_else(String::new, |table| format!(" in `{table}`"));
            push(
                problems,
                Severity::Error,
                DANGLING_REF,
                origin.location(path),
                format!("dangling reference id {id}{target_note}"),
            );
        }
        Value::Ref(RefValue::Key(key)) => {
            if let Some(table) = target
                && !target_exists(project, table, key)
            {
                if let Some(broken) = broken_target(project, table, key) {
                    push(
                        problems,
                        Severity::Error,
                        UNREADABLE_REF,
                        origin.location(path),
                        format!(
                            "`{table}` record `{key}` can't be read because its file {}",
                            broken.reason()
                        ),
                    );
                } else {
                    push(
                        problems,
                        Severity::Error,
                        MISSING_REF,
                        origin.location(path),
                        format!("`{table}` record `{key}` does not exist"),
                    );
                }
            }
        }
        Value::Ref(RefValue::None) => {
            if field
                .is_some_and(|field| matches!(field.reference, Some(FieldRef::Polymorphic { .. })))
                && let Some(table) = target
            {
                push(
                    problems,
                    Severity::Warning,
                    BEHAVIOR_TARGET_MISSING,
                    origin.location(path),
                    format!("NPC behavior type requires a `{table}` reference, but it is empty"),
                );
            }
        }
        Value::Int(0) => {
            if field
                .is_some_and(|field| matches!(field.reference, Some(FieldRef::Polymorphic { .. })))
                && let Some(table) = target
            {
                push(
                    problems,
                    Severity::Warning,
                    BEHAVIOR_TARGET_MISSING,
                    origin.location(path),
                    format!("NPC behavior type requires a `{table}` reference, but it is empty"),
                );
            }
        }
        _ => {}
    }
    let _ = schema;
}

/// The result of looking up one graphic reference in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GraphicLookup {
    Present,
    /// The library exists, but it has no bitmap for this entry.
    MissingEntry,
    /// The whole graphics library is absent from the project.
    MissingLibrary,
}

/// Looks up graphics entry `value` in `file`, distinguishing an absent library
/// (one warning for the library) from a missing entry (one error per use).
fn graphic_entry_lookup(project: &Project, file: &str, value: i64) -> GraphicLookup {
    if value <= 0 {
        return GraphicLookup::Present;
    }
    if !project.gfx_library_exists(file) {
        return GraphicLookup::MissingLibrary;
    }
    let Ok(id) = u32::try_from(value) else {
        return GraphicLookup::MissingEntry;
    };
    let ids = project.gfx_ids(file);
    let present = match crate::gfx_lib::library_info(file).map(|info| info.layout) {
        Some(crate::gfx_lib::LibraryLayout::CharacterBodies) => {
            id < crate::gfx_lib::BODY_SKIN_COUNT
                && ids
                    .iter()
                    .any(|resource| crate::gfx_lib::BODY_SHEETS.contains(resource))
        }
        Some(crate::gfx_lib::LibraryLayout::Sheets(_))
        | Some(crate::gfx_lib::LibraryLayout::OffsetResources { .. })
        | Some(crate::gfx_lib::LibraryLayout::Resources) => ids
            .iter()
            .any(|resource| crate::gfx_lib::entry_id_for_resource(file, *resource) == Some(id)),
        None => ids.contains(&id),
    };
    if present {
        GraphicLookup::Present
    } else {
        GraphicLookup::MissingEntry
    }
}

fn graphic_field_label(field: &Field, presentation: &crate::schema::FieldPresentation) -> String {
    presentation
        .label
        .clone()
        .or_else(|| field.hints.label.clone())
        .unwrap_or_else(|| field.name.replace(['_', '-'], " "))
}

#[allow(clippy::too_many_arguments)]
fn validate_graphic_field(
    project: &Project,
    origin: &Origin,
    field: &Field,
    presentation: &crate::schema::FieldPresentation,
    path: &FieldPath,
    value: &Value,
    file: &str,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    let Value::Int(number) = value else {
        return;
    };
    match graphic_entry_lookup(project, file, *number) {
        GraphicLookup::Present => {}
        GraphicLookup::MissingLibrary => {
            missing_libraries.insert(file.to_owned());
        }
        GraphicLookup::MissingEntry => {
            let label = graphic_field_label(field, presentation);
            let subject = match origin {
                Origin::Record { key, .. } | Origin::Attached { owner_key: key, .. } => {
                    format!("`{key}` ({label})")
                }
            };
            push(
                problems,
                Severity::Error,
                MISSING_GRAPHIC,
                origin.location(path),
                format!(
                    "{subject} refers to graphic {number}, which does not exist in {}",
                    project.gfx_display_name(file)
                ),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_doll_graphic(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    field: &Field,
    presentation: &crate::schema::FieldPresentation,
    path: &FieldPath,
    value: &Value,
    record: &Record,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    let Value::Int(number) = value else {
        return;
    };
    if *number <= 0 {
        return;
    }
    let Some(kind) = crate::gfx_usage::item_slot_kind_for_record(schema, record) else {
        return;
    };
    let type_field = schema.fields.iter().find(|f| f.role(&Role::ItemType));
    let gender_field = type_field
        .and_then(|f| schema.field_enum_attr(f, record, "gender_field"))
        .and_then(crate::schema::EnumAttrValue::as_str)
        .map(str::to_owned);
    let male = gender_field
        .as_deref()
        .and_then(|name| record.get(name))
        .map(|value| match value {
            Value::Int(value) => *value != 0,
            Value::Bool(value) => *value,
            _ => false,
        })
        .unwrap_or(false);
    let mut files: Vec<&'static str> = Vec::new();
    if gender_field.is_some() {
        if let Some(file) = crate::gfx_lib::paperdoll_file(kind, male) {
            files.push(file);
        }
    } else {
        for male in [true, false] {
            if let Some(file) = crate::gfx_lib::paperdoll_file(kind, male)
                && !files.contains(&file)
            {
                files.push(file);
            }
        }
    }
    let label = graphic_field_label(field, presentation);
    let subject = match origin {
        Origin::Record { key, .. } | Origin::Attached { owner_key: key, .. } => {
            format!("`{key}` ({label})")
        }
    };
    for file in files {
        match graphic_entry_lookup(project, file, *number) {
            GraphicLookup::Present => {}
            GraphicLookup::MissingLibrary => {
                missing_libraries.insert(file.to_owned());
            }
            GraphicLookup::MissingEntry => push(
                problems,
                Severity::Error,
                MISSING_GRAPHIC,
                origin.location(path),
                format!(
                    "{subject} refers to graphic {number}, which does not exist in {}",
                    project.gfx_display_name(file)
                ),
            ),
        }
    }
}

/// Whether a schema field holds a character level (NPC level, level
/// requirement, level threshold or maximum skill level).
fn is_level_field(field: &Field) -> bool {
    matches!(field.ty, FieldType::Int { .. })
        && (field.hints.unit.as_deref() == Some("level") || field.name.contains("level"))
}

fn level_cap_message(number: i64, cap: i64, max_level: i64, capacity: i64) -> String {
    if max_level > capacity {
        format!(
            "level {number} exceeds the level cap {cap} (field encoding holds at most {capacity}; formulas.toml max_level is {max_level})"
        )
    } else {
        format!("level {number} exceeds the level cap {cap} (formulas.toml max_level)")
    }
}

/// The broken file for a record/map/quest target, when there is one.
fn broken_target<'a>(
    project: &'a Project,
    table: &str,
    key: &Key,
) -> Option<&'a crate::project::BrokenFile> {
    if project.broken_files.is_empty() {
        return None;
    }
    if table == "quests" {
        let prefix = format!("quests/{key}.");
        return project
            .broken_files
            .values()
            .find(|file| file.path.starts_with(&prefix));
    }
    project.broken_record_file(table, key)
}

fn target_exists(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.map_documents.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_int_bounds(
    problems: &mut Vec<Problem>,
    schema: &Schema,
    origin: &Origin,
    path: &FieldPath,
    field: Option<&Field>,
    number: i64,
    min: i64,
    max: i64,
) {
    if number >= min && number <= max {
        return;
    }
    let (capacity_min, capacity_max) = schema
        .int_storage_capacity(path.as_str())
        .unwrap_or((min, max));
    if number < capacity_min || number > capacity_max {
        push(
            problems,
            Severity::Error,
            VALUE_OUT_OF_BOUNDS,
            origin.location(path),
            format!(
                "value {number} is outside the encoding capacity {capacity_min}..={capacity_max}"
            ),
        );
    } else {
        let label = field
            .and_then(|field| field.hints.label.as_deref())
            .or_else(|| field.map(|field| field.name.as_str()))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                path.as_str()
                    .rsplit('.')
                    .next()
                    .unwrap_or(path.as_str())
                    .split('[')
                    .next()
                    .unwrap_or("")
                    .to_owned()
            });
        let name = field.map(|field| field.name.as_str()).unwrap_or(&label);
        push(
            problems,
            Severity::Warning,
            VALUE_OUT_OF_RANGE,
            origin.location(path),
            format!("{label}: value {number} is outside the game range {min}..={max} ({name})"),
        );
    }
}

fn push_out_of_range(
    problems: &mut Vec<Problem>,
    origin: &Origin,
    path: &FieldPath,
    field: &Field,
    number: i64,
    min: i64,
    max: i64,
) {
    let label = field.hints.label.as_deref().unwrap_or(field.name.as_str());
    push(
        problems,
        Severity::Warning,
        VALUE_OUT_OF_RANGE,
        origin.location(path),
        format!(
            "{label}: value {number} is outside the game range {min}..={max} ({})",
            field.name
        ),
    );
}

#[allow(clippy::too_many_arguments)]
fn validate_type_value(
    project: &Project,
    schema: &Schema,
    origin: &Origin,
    ty: &FieldType,
    value: &Value,
    path: &FieldPath,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    match ty {
        FieldType::Int { min, max } => {
            if let Value::Int(number) = value {
                validate_int_bounds(problems, schema, origin, path, None, *number, *min, *max);
            }
        }
        FieldType::String { max_length } => {
            if let Value::Str(text) = value
                && text.len() > *max_length as usize
            {
                push(
                    problems,
                    Severity::Error,
                    VALUE_OUT_OF_BOUNDS,
                    origin.location(path),
                    format!(
                        "string is {} bytes, longer than the maximum {max_length}",
                        text.len()
                    ),
                );
            }
        }
        FieldType::Bool => {}
        FieldType::Enum { name } => match value {
            Value::Int(number) => {
                push(
                    problems,
                    Severity::Error,
                    UNKNOWN_ENUM_VALUE,
                    origin.location(path),
                    format!(
                        "integer {number} stored where an enum `{name}` variant name is expected"
                    ),
                );
            }
            Value::Enum(variant) => {
                let known = schema
                    .enum_def(name)
                    .is_some_and(|definition| definition.value(variant).is_some());
                if !known {
                    push(
                        problems,
                        Severity::Error,
                        UNKNOWN_ENUM_VALUE,
                        origin.location(path),
                        format!("`{variant}` is not a variant of enum `{name}`"),
                    );
                }
            }
            _ => {}
        },
        FieldType::List {
            item,
            min_items,
            max_items,
        } => {
            if let Value::List(values) = value {
                if values.len() < *min_items as usize || values.len() > *max_items as usize {
                    push(
                        problems,
                        Severity::Error,
                        LIST_SIZE,
                        origin.location(path),
                        format!(
                            "list has {} item(s), outside {min_items}..={max_items}",
                            values.len()
                        ),
                    );
                }
                for (index, element) in values.iter().enumerate() {
                    let element_path = path.index(index);
                    validate_type_value(
                        project,
                        schema,
                        origin,
                        item,
                        element,
                        &element_path,
                        problems,
                        missing_libraries,
                    );
                }
            }
        }
        FieldType::Struct(subfields) => {
            if let Value::Struct(inner) = value {
                validate_fields(
                    project,
                    schema,
                    origin,
                    subfields,
                    inner,
                    path,
                    problems,
                    missing_libraries,
                );
            }
        }
    }
}

fn arena_record_int(record: &Record, field: Option<&Field>) -> Option<i64> {
    match record.get(&field?.name)? {
        Value::Int(value) => Some(*value),
        _ => None,
    }
}

fn arena_role<'a>(schema: &'a Schema, role: &Role) -> Option<&'a Field> {
    schema.fields.iter().find(|field| field.role(role))
}

fn place_field<'a>(fields: &'a [Field], role: &Role) -> Option<&'a Field> {
    fields.iter().find(|field| field.role(role))
}

fn place_int(place: &Record, field: Option<&Field>) -> Option<i64> {
    match place.get(&field?.name)? {
        Value::Int(value) => Some(*value),
        _ => None,
    }
}

struct ArenaPlace {
    from: (i64, i64),
    to: (i64, i64),
}

fn arena_places(record: &Record, field: &Field) -> Vec<ArenaPlace> {
    let Some(Value::List(rows)) = record.get(&field.name) else {
        return Vec::new();
    };
    let FieldType::List { item, .. } = &field.ty else {
        return Vec::new();
    };
    let FieldType::Struct(fields) = item.as_ref() else {
        return Vec::new();
    };
    let from_x = place_field(fields, &Role::CoordX(Some("from".to_owned())));
    let from_y = place_field(fields, &Role::CoordY(Some("from".to_owned())));
    let to_x = place_field(fields, &Role::CoordX(Some("to".to_owned())));
    let to_y = place_field(fields, &Role::CoordY(Some("to".to_owned())));
    let mut out = Vec::new();
    for row in rows {
        let Value::Struct(place) = row else {
            continue;
        };
        let (Some(fx), Some(fy), Some(tx), Some(ty)) = (
            place_int(place, from_x),
            place_int(place, from_y),
            place_int(place, to_x),
            place_int(place, to_y),
        ) else {
            continue;
        };
        out.push(ArenaPlace {
            from: (fx, fy),
            to: (tx, ty),
        });
    }
    out
}

/// Checks the arena table's map uniqueness, place tiles, waiting tile spec and
/// fighter count. The rules follow eo-verity server/src/arenas/Arenas.cpp
/// checkMaps and the original client's Arena tile warning.
fn validate_arenas(project: &Project, problems: &mut Vec<Problem>) {
    let Some(schema) = project.schemas.get("arenas") else {
        return;
    };
    let Some(records) = project.tables.get("arenas") else {
        return;
    };
    let map_field = arena_role(schema, &Role::ArenaMap);
    let fighters_field = arena_role(schema, &Role::ArenaFighters);
    let places_field = arena_role(schema, &Role::ArenaPlaces);
    let mut maps_seen: BTreeMap<String, Key> = BTreeMap::new();
    let map_schema = project.map_schema();
    for (key, record) in records {
        let origin = Origin::Record {
            table: "arenas".to_owned(),
            key: key.clone(),
        };
        let map_key = map_field
            .and_then(|field| record.get(&field.name))
            .and_then(|value| resolve_ref_key(project, "maps", value));
        if let Some(map_field) = map_field
            && let Some(map_ref) = record.get(&map_field.name)
        {
            let map_label = match map_ref {
                Value::Ref(RefValue::Key(target)) => Some(target.to_string()),
                Value::Ref(RefValue::Dangling(id)) => Some(format!("id {id}")),
                Value::Int(id) if *id > 0 => Some(format!("id {id}")),
                _ => None,
            };
            let dedup = map_label.unwrap_or_else(|| key.to_string());
            if let Some(first) = maps_seen.insert(dedup.clone(), key.clone()) {
                push(
                    problems,
                    Severity::Error,
                    ARENA_MAP_TWICE,
                    origin.location(&FieldPath::new(map_field.name.clone())),
                    format!(
                        "map `{dedup}` already has an arena (`{first}`); a map can have one arena"
                    ),
                );
            }
        }
        if arena_record_int(record, fighters_field).is_some_and(|value| value <= 0) {
            let path = fighters_field
                .map(|field| FieldPath::new(field.name.clone()))
                .unwrap_or_default();
            push(
                problems,
                Severity::Warning,
                ARENA_FIGHTERS_ZERO,
                origin.location(&path),
                "a fighter count of 0 or below holds every round, so no round starts".to_owned(),
            );
        }
        let Some(places_field) = places_field else {
            continue;
        };
        let places = arena_places(record, places_field);
        let places_path = FieldPath::new(places_field.name.clone());
        if places.is_empty() {
            push(
                problems,
                Severity::Warning,
                ARENA_NO_PLACES,
                origin.location(&places_path),
                "the arena has no places, so it moves no players".to_owned(),
            );
        }
        let mut waiting: BTreeMap<(i64, i64), usize> = BTreeMap::new();
        for (index, place) in places.iter().enumerate() {
            let row_path = places_path.index(index);
            if let Some(first) = waiting.insert(place.from, index) {
                push(
                    problems,
                    Severity::Warning,
                    ARENA_WAITING_TILE_TWICE,
                    origin.location(&row_path),
                    format!(
                        "the waiting tile ({},{}) is already used by place {}",
                        place.from.0,
                        place.from.1,
                        first + 1
                    ),
                );
            }
            let Some(map) = map_key
                .as_ref()
                .and_then(|map_key| project.map_documents.get(map_key))
            else {
                continue;
            };
            let Some(map_schema) = map_schema else {
                continue;
            };
            let mut check_tile = |tile: (i64, i64), is_waiting: bool| {
                let (Ok(x), Ok(y)) = (i32::try_from(tile.0), i32::try_from(tile.1)) else {
                    push(
                        problems,
                        Severity::Error,
                        ARENA_PLACE_OFF_MAP,
                        origin.location(&row_path),
                        format!(
                            "place tile ({},{}) is outside map bounds 0..={}, 0..={}",
                            tile.0,
                            tile.1,
                            map_width(map, map_schema),
                            map_height(map, map_schema)
                        ),
                    );
                    return;
                };
                if !map_in_bounds(map_schema, map, x, y) {
                    push(
                        problems,
                        Severity::Error,
                        ARENA_PLACE_OFF_MAP,
                        origin.location(&row_path),
                        format!(
                            "place tile ({},{}) is outside map bounds 0..={}, 0..={}",
                            tile.0,
                            tile.1,
                            map_width(map, map_schema),
                            map_height(map, map_schema)
                        ),
                    );
                    return;
                }
                let Some(spec) = spec_i32_at(map, map_schema, x, y) else {
                    if is_waiting {
                        push(
                            problems,
                            Severity::Info,
                            ARENA_WAITING_TILE_NOT_ARENA,
                            origin.location(&row_path),
                            format!(
                                "waiting tile ({},{}) is not an Arena tile; the client warns players there",
                                tile.0, tile.1
                            ),
                        );
                    }
                    return;
                };
                let glyph = spec_attr_str(map_schema, spec, "glyph").unwrap_or("");
                let variant = spec_variant(map_schema, spec).unwrap_or("");
                let is_wall =
                    variant.eq_ignore_ascii_case("wall") || glyph.eq_ignore_ascii_case("wall");
                if is_wall {
                    push(
                        problems,
                        Severity::Warning,
                        ARENA_PLACE_ON_WALL,
                        origin.location(&row_path),
                        format!("place tile ({},{}) is on a wall", tile.0, tile.1),
                    );
                }
                if is_waiting {
                    let is_arena = variant.eq_ignore_ascii_case("arena")
                        || glyph.eq_ignore_ascii_case("arena");
                    if !is_arena {
                        push(
                            problems,
                            Severity::Info,
                            ARENA_WAITING_TILE_NOT_ARENA,
                            origin.location(&row_path),
                            format!(
                                "waiting tile ({},{}) is not an Arena tile; the client warns players there",
                                tile.0, tile.1
                            ),
                        );
                    }
                }
            };
            check_tile(place.from, true);
            check_tile(place.to, false);
        }
    }
}

fn map_in_bounds(schema: &Schema, map: &MapDocument, x: i32, y: i32) -> bool {
    // The project map header keeps the EMF stored char: the logical map size
    // is width+1 by height+1, so x/y range from 0 through width/height inclusive.
    // eo-verity client `Mapprotection.cpp:534` checks `x <= width && y <= height`;
    // server `Mapcontrol.cpp:879-880` adds one when loading.
    x >= 0 && y >= 0 && x <= map_width(map, schema) && y <= map_height(map, schema)
}

fn validate_maps(
    project: &Project,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    let Some(schema) = project.map_schema() else {
        return;
    };
    for (map_key, map) in &project.map_documents {
        validate_map(project, schema, map_key, map, problems, missing_libraries);
    }
}

fn entity_path(
    layer: &crate::schema::EntityLayerDef,
    index: usize,
    coord: Option<(i32, i32)>,
) -> String {
    if layer.row_grouped
        && let Some((x, y)) = coord
    {
        return format!("{}[{},{}]", layer.key, x, y);
    }
    format!("{}[{}]", layer.key, index)
}

fn requires_noun(layer: &crate::schema::EntityLayerDef, count: usize) -> String {
    let singular = match layer.role.as_deref() {
        Some("item_spawn") => "chest item",
        Some("npc_spawn") => "NPC spawn",
        Some("warp") => "warp",
        Some("sign") => "sign",
        Some("door_key") => "legacy door key",
        _ => return crate::link::sentence_case_label(&layer.label),
    };
    if count == 1 {
        singular.to_owned()
    } else {
        format!("{singular}s")
    }
}

fn blocked_spec_phrase(label: &str) -> String {
    let lower = label.trim().to_ascii_lowercase();
    if lower.starts_with("chair") {
        return "a chair".to_owned();
    }
    let noun = if let Some(rest) = lower.strip_prefix("npc ") {
        format!("NPC {rest}")
    } else {
        lower
    };
    let article = if noun.starts_with("NPC ")
        || matches!(noun.chars().next(), Some('a' | 'e' | 'i' | 'o' | 'u'))
    {
        "an"
    } else {
        "a"
    };
    format!("{article} {noun}")
}

#[derive(Debug)]
struct BlockedLanding {
    count: usize,
    location: Location,
    label: Option<String>,
}

fn validate_map(
    project: &Project,
    schema: &Schema,
    map_key: &Key,
    map: &MapDocument,
    problems: &mut Vec<Problem>,
    missing_libraries: &mut BTreeSet<String>,
) {
    let width = map_width(map, schema);
    let height = map_height(map, schema);
    let Some(map_schema) = &schema.map else {
        return;
    };
    let mut present_graphics: std::collections::BTreeMap<String, BTreeSet<u32>> =
        std::collections::BTreeMap::new();
    for layer_def in &map_schema.graphic_layers {
        present_graphics
            .entry(layer_def.gfx.clone())
            .or_insert_with(|| project.gfx_ids(&layer_def.gfx).into_iter().collect());
    }
    let spec_grid = map_schema
        .grid_layers
        .iter()
        .find(|grid| grid.role.as_deref() == Some(crate::schema::GRID_LAYER_ROLE_SPEC));
    let warp_layer = crate::map_model::entity_layer_by_role(schema, "warp");
    let mut warp_tiles_by_map: std::collections::HashMap<
        Key,
        std::collections::HashSet<(i32, i32)>,
    > = std::collections::HashMap::new();
    let mut blocked_landings: BTreeMap<(Key, i32, i32), BlockedLanding> = BTreeMap::new();

    for layer in &map_schema.entity_layers {
        let records = entity_layer_records(map, &layer.key);
        // The schema `requires` rule is a tile-level data hint, not a fatal
        // error: vanilla maps contain chest items placed over non-Chest specs
        // and the original server simply ignores them. Group all offending
        // records per tile so a stack of four chest items is one warning.
        let requirement = layer.requires.as_ref();
        let grid_def = requirement.and_then(|requirement| {
            map_schema
                .grid_layers
                .iter()
                .find(|grid| grid.key == requirement.grid)
        });
        let grid_enum = grid_def.and_then(|grid| schema.enum_def(&grid.enum_name));
        let expected = match (requirement, grid_enum) {
            (Some(requirement), Some(definition)) => definition
                .flag(&requirement.flag)
                .map(|members| {
                    let mut labels: Vec<String> = members
                        .iter()
                        .map(|member| {
                            definition
                                .attr(member, "label")
                                .and_then(crate::schema::EnumAttrValue::as_str)
                                .map(str::to_owned)
                                .unwrap_or_else(|| member.clone())
                        })
                        .collect();
                    labels.sort();
                    labels.dedup();
                    labels.join(" / ")
                })
                .filter(|labels| !labels.is_empty())
                .unwrap_or_else(|| requirement.flag.clone()),
            (Some(requirement), None) => requirement.flag.clone(),
            _ => String::new(),
        };
        let mut missing_by_tile: std::collections::BTreeMap<(i32, i32), (usize, usize)> =
            std::collections::BTreeMap::new();
        for (index, record) in records.iter().enumerate() {
            let coord = entity_coord(&layer.fields, record);
            let base = entity_path(layer, index, coord);
            let path = FieldPath::new(base.clone());
            let role = layer.role.as_deref().unwrap_or("");
            let x = coord.map_or(0, |value| value.0);
            let y = coord.map_or(0, |value| value.1);
            let location = map_location(map_key, coord.map(|_| x), coord.map(|_| y), &path);
            let off_map = coord.is_some_and(|(x, y)| !map_in_bounds(schema, map, x, y));
            if let Some((x, y)) = coord
                && off_map
            {
                let (code, noun) = match role {
                    "npc_spawn" => (SPAWN_OFF_MAP, "spawn"),
                    "item_spawn" => (CHEST_OFF_MAP, "item spawn"),
                    "warp" => (WARP_OFF_MAP, "warp"),
                    "sign" => (SIGN_OFF_MAP, "sign"),
                    _ => (TILE_OFF_MAP, "entity"),
                };
                push(
                    problems,
                    Severity::Error,
                    code,
                    location.clone(),
                    format!("{noun} ({x},{y}) is outside map bounds 0..={width}, 0..={height}"),
                );
            }

            if let Some(requirement) = requirement {
                let satisfied = coord.is_some_and(|(x, y)| {
                    let Some(grid_def) = grid_def else {
                        return false;
                    };
                    let Some(grid_enum) = grid_enum else {
                        return false;
                    };
                    let value = map
                        .grid_layers
                        .get(&grid_def.key)
                        .and_then(|layer| layer.rows.iter().find(|row| row.y == y))
                        .and_then(|row| row.tiles.iter().find(|tile| tile.x == x))
                        .map(|tile| &tile.value);
                    match value {
                        Some(Value::Enum(label)) => grid_enum.has_flag(label, &requirement.flag),
                        Some(Value::Int(number)) => grid_enum
                            .variant(*number)
                            .is_some_and(|label| grid_enum.has_flag(label, &requirement.flag)),
                        _ => false,
                    }
                });
                // Off-map tiles already have an off-map error; do not stack a
                // second requires warning on the same tile.
                if !satisfied && !off_map {
                    if let Some((x, y)) = coord {
                        let entry = missing_by_tile.entry((x, y)).or_insert((0, index));
                        entry.0 += 1;
                    } else {
                        push(
                            problems,
                            Severity::Warning,
                            ENTITY_REQUIRES,
                            location.clone(),
                            format!(
                                "1 {} without coordinates has no {expected} spec under it",
                                requires_noun(layer, 1)
                            ),
                        );
                    }
                }
            }

            // Level-cap checks on schema fields that hold character levels.
            let max_level = i64::from(project.formulas.max_level);
            let capacity = EO_CHAR_MAX;
            let cap = max_level.min(capacity);
            for field in &layer.fields {
                if !is_level_field(field) {
                    continue;
                }
                let Some(value) = record
                    .get(&field.name)
                    .and_then(crate::map_model::value_i32)
                else {
                    continue;
                };
                let level_required = i64::from(value);
                if level_required > cap {
                    push(
                        problems,
                        Severity::Error,
                        LEVEL_ABOVE_CAP,
                        map_location(
                            map_key,
                            coord.map(|_| x),
                            coord.map(|_| y),
                            &path.field(&field.name),
                        ),
                        level_cap_message(level_required, cap, max_level, capacity),
                    );
                }
            }

            for reference in entity_refs(layer, record) {
                if reference.table == "maps" {
                    continue;
                }
                validate_map_ref(
                    project,
                    map_key,
                    x,
                    y,
                    &FieldPath::new(format!("{base}.{}", reference.path)),
                    &reference.table,
                    reference.value,
                    problems,
                );
            }
            for triple in entity_coord_triples(layer, record) {
                if triple.table.as_deref() != Some("maps") {
                    continue;
                }
                let map_path = FieldPath::new(format!("{base}.{}", triple.path));
                match &triple.map {
                    RefValue::Dangling(id) => push(
                        problems,
                        Severity::Error,
                        DANGLING_REF,
                        map_location(map_key, coord.map(|_| x), coord.map(|_| y), &map_path),
                        format!("dangling reference id {id} in `maps`"),
                    ),
                    RefValue::Key(destination_key) => {
                        match project.map_documents.get(destination_key) {
                            None => {
                                if let Some(broken) =
                                    broken_target(project, "maps", destination_key)
                                {
                                    push(
                                        problems,
                                        Severity::Error,
                                        UNREADABLE_REF,
                                        map_location(
                                            map_key,
                                            coord.map(|_| x),
                                            coord.map(|_| y),
                                            &map_path,
                                        ),
                                        format!(
                                            "`maps` record `{destination_key}` can't be read because its file {}",
                                            broken.reason()
                                        ),
                                    );
                                } else {
                                    push(
                                        problems,
                                        Severity::Error,
                                        MISSING_REF,
                                        map_location(
                                            map_key,
                                            coord.map(|_| x),
                                            coord.map(|_| y),
                                            &map_path,
                                        ),
                                        format!("`maps` record `{destination_key}` does not exist"),
                                    );
                                }
                            }
                            Some(destination) => {
                                if !map_in_bounds(schema, destination, triple.x, triple.y) {
                                    push(
                                        problems,
                                        Severity::Error,
                                        WARP_TARGET_OFF_MAP,
                                        location.clone(),
                                        format!(
                                            "warp destination ({},{}) is outside `{destination_key}` bounds 0..={}, 0..={}",
                                            triple.x,
                                            triple.y,
                                            map_width(destination, schema),
                                            map_height(destination, schema)
                                        ),
                                    );
                                } else {
                                    let destination_warps = warp_layer.map(|warp| {
                                        warp_tiles_by_map
                                            .entry(destination_key.clone())
                                            .or_insert_with(|| {
                                                entity_layer_records(destination, &warp.key)
                                                    .iter()
                                                    .filter_map(|record| {
                                                        entity_coord(&warp.fields, record)
                                                    })
                                                    .collect()
                                            })
                                    });
                                    let has_warp = destination_warps
                                        .is_some_and(|tiles| tiles.contains(&(triple.x, triple.y)));
                                    // Client map loading clears blocked and tile-spec
                                    // on warp source tiles (`Mapprotection.cpp:277-309`);
                                    // otherwise stored specs 0/18, 1..=16 except open door
                                    // 10 and passable 12, and 20..=28 block walking
                                    // (`Mapprotection.cpp:236-275,530-561`).
                                    let blocked_label = if has_warp {
                                        None
                                    } else {
                                        spec_grid.and_then(|grid| {
                                            let value = crate::map_model::grid_cell(
                                                destination,
                                                &grid.key,
                                                triple.x,
                                                triple.y,
                                            )?;
                                            let stored = crate::map_model::enum_value_i32(
                                                schema,
                                                &grid.enum_name,
                                                &value,
                                            );
                                            let blocked = stored == 0
                                                || stored == 18
                                                || ((1..=16).contains(&stored)
                                                    && stored != 10
                                                    && stored != 12)
                                                || (20..=28).contains(&stored);
                                            blocked.then(|| {
                                                crate::map_model::spec_attr_str(
                                                    schema, stored, "label",
                                                )
                                                .map(str::to_owned)
                                                .or_else(|| {
                                                    crate::map_model::spec_variant(schema, stored)
                                                        .map(str::to_owned)
                                                })
                                            })
                                        })
                                    };
                                    if let Some(label) = blocked_label {
                                        let entry = blocked_landings
                                            .entry((destination_key.clone(), triple.x, triple.y))
                                            .or_insert_with(|| BlockedLanding {
                                                count: 0,
                                                location: location.clone(),
                                                label,
                                            });
                                        entry.count += 1;
                                    }
                                }
                            }
                        }
                    }
                    RefValue::None => {}
                }
            }
        }
        let mut missing_tiles: Vec<((i32, i32), (usize, usize))> =
            missing_by_tile.into_iter().collect();
        missing_tiles.sort_by_key(|((x, y), _)| (*y, *x));
        for ((x, y), (count, first_index)) in missing_tiles {
            let base = entity_path(layer, first_index, Some((x, y)));
            let path = FieldPath::new(base);
            let noun = requires_noun(layer, count);
            let (verb, pronoun) = if count == 1 {
                ("has", "it")
            } else {
                ("have", "them")
            };
            push(
                problems,
                Severity::Warning,
                ENTITY_REQUIRES,
                map_location(map_key, Some(x), Some(y), &path),
                format!("{count} {noun} at ({x},{y}) {verb} no {expected} spec under {pronoun}"),
            );
        }
    }

    for ((destination_key, x, y), landing) in blocked_landings {
        let by = landing
            .label
            .as_deref()
            .map(|label| format!(" by {}", blocked_spec_phrase(label)))
            .unwrap_or_default();
        let message = if landing.count == 1 {
            format!("warp lands on `{destination_key}` ({x}, {y}), which is blocked{by}")
        } else {
            format!(
                "{} warps land on `{destination_key}` ({x}, {y}), which is blocked{by}",
                landing.count
            )
        };
        push(
            problems,
            Severity::Warning,
            WARP_TARGET_BLOCKED,
            landing.location,
            message,
        );
    }

    if let Some(grid_def) = crate::map_model::spec_grid_def(schema)
        && let Some(grid) = map.grid_layers.get(&grid_def.key)
    {
        for row in &grid.rows {
            for tile in &row.tiles {
                if !map_in_bounds(schema, map, tile.x, row.y) {
                    let path = FieldPath::new(format!("{}[{},{}]", grid_def.key, row.y, tile.x));
                    push(
                        problems,
                        Severity::Error,
                        TILE_OFF_MAP,
                        map_location(map_key, Some(tile.x), Some(row.y), &path),
                        format!(
                            "tile ({},{}) on layer `{}` is outside map bounds 0..={width}, 0..={height}",
                            tile.x, row.y, grid_def.key
                        ),
                    );
                }
            }
        }
    }

    for layer_def in &map_schema.graphic_layers {
        let layer_name = &layer_def.key;
        let present = present_graphics.get(&layer_def.gfx);
        let library_missing = !project.gfx_library_exists(&layer_def.gfx);
        let resource_present = |resource: i64| -> bool {
            u32::try_from(resource)
                .ok()
                .is_some_and(|resource| present.is_some_and(|ids| ids.contains(&resource)))
        };
        // Header fill field pre-fills every cell of this graphic layer.
        if let Some(fill_field) = layer_def.fill_field.as_deref() {
            let fill = crate::map_model::layer_fill_tile(map, layer_def);
            if fill >= 1 && library_missing {
                missing_libraries.insert(layer_def.gfx.clone());
            }
            if fill >= 1 && !library_missing {
                let resource = i64::from(fill) + i64::from(layer_def.resource_offset);
                if !resource_present(resource) {
                    let path = FieldPath::new(fill_field);
                    push(
                        problems,
                        Severity::Error,
                        MISSING_GRAPHIC,
                        map_location(map_key, None, None, &path),
                        format!(
                            "{} fill uses graphic {fill}, which does not exist in {}",
                            layer_def.label,
                            project.gfx_display_name(&layer_def.gfx)
                        ),
                    );
                }
            }
        }
        let Some(layer) = map.graphic_layers.get(&layer_def.key) else {
            continue;
        };
        let mut missing: std::collections::BTreeMap<i32, (usize, i32, i32)> =
            std::collections::BTreeMap::new();
        for row in &layer.rows {
            for tile in &row.tiles {
                if !map_in_bounds(schema, map, tile.x, row.y) {
                    let path = FieldPath::new(format!("layers.{layer_name}[{},{}]", row.y, tile.x));
                    push(
                        problems,
                        Severity::Error,
                        TILE_OFF_MAP,
                        map_location(map_key, Some(tile.x), Some(row.y), &path),
                        format!(
                            "tile ({},{}) on layer `{layer_name}` is outside map bounds 0..={width}, 0..={height}",
                            tile.x, row.y
                        ),
                    );
                }
                if tile.graphic >= 1 && library_missing {
                    missing_libraries.insert(layer_def.gfx.clone());
                }
                if tile.graphic >= 1 && !library_missing {
                    let resource = i64::from(tile.graphic) + i64::from(layer_def.resource_offset);
                    if !resource_present(resource) {
                        let entry = missing.entry(tile.graphic).or_insert((0, tile.x, row.y));
                        entry.0 += 1;
                        if (row.y, tile.x) < (entry.2, entry.1) {
                            entry.1 = tile.x;
                            entry.2 = row.y;
                        }
                    }
                }
            }
        }
        for (graphic, (count, first_x, first_y)) in missing {
            let path = FieldPath::new(format!("layers.{layer_name}[{},{}]", first_y, first_x));
            let message = if count == 1 {
                format!(
                    "{} tile ({},{}) uses graphic {graphic}, which does not exist in {}",
                    layer_def.label,
                    first_x,
                    first_y,
                    project.gfx_display_name(&layer_def.gfx)
                )
            } else {
                format!(
                    "{count} {} tiles from ({},{}) use graphic {graphic}, which does not exist in {}",
                    layer_def.label,
                    first_x,
                    first_y,
                    project.gfx_display_name(&layer_def.gfx)
                )
            };
            push(
                problems,
                Severity::Error,
                MISSING_GRAPHIC,
                map_location(map_key, Some(first_x), Some(first_y), &path),
                message,
            );
        }
    }

    // Header fields with an explicit graphic role (custom schemas).
    for field in &schema.fields {
        let Some(Value::Int(number)) = map.header.get(&field.name) else {
            continue;
        };
        let presentation = field.presentation_for(&map.header);
        for role in &presentation.roles {
            let Role::Graphic(Some(file)) = role else {
                continue;
            };
            match graphic_entry_lookup(project, file, *number) {
                GraphicLookup::Present => {}
                GraphicLookup::MissingLibrary => {
                    missing_libraries.insert(file.clone());
                }
                GraphicLookup::MissingEntry => {
                    let path = FieldPath::new(&field.name);
                    push(
                        problems,
                        Severity::Error,
                        MISSING_GRAPHIC,
                        map_location(map_key, None, None, &path),
                        format!(
                            "{} uses graphic {number}, which does not exist in {}",
                            graphic_field_label(field, &presentation),
                            project.gfx_display_name(file)
                        ),
                    );
                }
            }
        }
    }
}

fn map_location(key: &Key, x: Option<i32>, y: Option<i32>, path: &FieldPath) -> Location {
    Location::Map {
        key: key.clone(),
        x,
        y,
        path: path.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
fn validate_map_ref(
    project: &Project,
    map_key: &Key,
    x: i32,
    y: i32,
    path: &FieldPath,
    table: &str,
    reference: &RefValue,
    problems: &mut Vec<Problem>,
) {
    match reference {
        RefValue::Dangling(id) => push(
            problems,
            Severity::Error,
            DANGLING_REF,
            map_location(map_key, Some(x), Some(y), path),
            format!("dangling reference id {id} in `{table}`"),
        ),
        RefValue::Key(key) => {
            if !target_exists(project, table, key) {
                if let Some(broken) = broken_target(project, table, key) {
                    push(
                        problems,
                        Severity::Error,
                        UNREADABLE_REF,
                        map_location(map_key, Some(x), Some(y), path),
                        format!(
                            "`{table}` record `{key}` can't be read because its file {}",
                            broken.reason()
                        ),
                    );
                } else {
                    push(
                        problems,
                        Severity::Error,
                        MISSING_REF,
                        map_location(map_key, Some(x), Some(y), path),
                        format!("`{table}` record `{key}` does not exist"),
                    );
                }
            }
        }
        RefValue::None => {}
    }
}

struct DropEntry {
    rate: i64,
    min_amount: Option<i64>,
    path: FieldPath,
    item: Option<String>,
}

fn validate_unreachable_drops(project: &Project, problems: &mut Vec<Problem>) {
    for (table, by_owner) in &project.attached {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        for (owner_key, records) in by_owner {
            validate_unreachable_drops_for_owner(
                project, schema, attachment, owner_key, records, problems,
            );
        }
    }
}

fn validate_unreachable_drops_for_owner(
    project: &Project,
    schema: &Schema,
    attachment: &crate::schema::Attachment,
    owner_key: &Key,
    records: &[Record],
    problems: &mut Vec<Problem>,
) {
    let _ = project;
    let mut entries: Vec<(usize, DropEntry)> = Vec::new();
    for (record_index, record) in records.iter().enumerate() {
        collect_drops(
            &schema.fields,
            record,
            &FieldPath::default(),
            record_index,
            &mut entries,
        );
    }
    if entries.is_empty() {
        return;
    }
    let stored: Vec<u32> = entries
        .iter()
        .map(|(_, entry)| entry.rate.clamp(0, i64::from(u32::MAX)) as u32)
        .collect();
    let effective = effective_drop_rates(&stored);
    for (drop_index, ((record_index, entry), (&stored_rate, &effective_rate))) in entries
        .iter()
        .zip(stored.iter().zip(effective.iter()))
        .enumerate()
    {
        let number = drop_index + 1;
        let item = entry
            .item
            .as_ref()
            .map(|item| format!(" (item {item})"))
            .unwrap_or_default();
        let message = if effective_rate < stored_rate {
            if effective_rate == 0 {
                format!("drop {number}{item} never drops: earlier drops already cover 100%")
            } else {
                let covered: u64 = stored[..drop_index]
                    .iter()
                    .map(|&rate| u64::from(rate))
                    .sum();
                format!(
                    "drop {number}{item} drops at {} instead of {}: the rows above already use {}",
                    format_percent(i64::from(effective_rate)),
                    format_percent(i64::from(stored_rate)),
                    format_percent(covered as i64)
                )
            }
        } else if stored_rate == 0 {
            format!("drop {number}{item} never drops: its chance is 0")
        } else if entry.min_amount.is_some_and(|min| min <= 0) {
            format!("drop {number}{item} never drops: its minimum amount is 0")
        } else {
            continue;
        };
        let location = Origin::Attached {
            owner_table: attachment.table.clone(),
            owner_key: owner_key.clone(),
            table: schema.table.clone(),
            index: *record_index,
        }
        .location(&entry.path);
        push(
            problems,
            Severity::Info,
            UNREACHABLE_DROP,
            location,
            message,
        );
    }
}

fn collect_drops(
    fields: &[Field],
    record: &Record,
    prefix: &FieldPath,
    record_index: usize,
    out: &mut Vec<(usize, DropEntry)>,
) {
    if let Some(rate_field) = fields.iter().find(|field| field.role(&Role::DropRate))
        && let Some(Value::Int(rate)) = record.get(&rate_field.name)
    {
        let min_amount = fields
            .iter()
            .find(|field| field.role(&Role::MinAmount))
            .and_then(|field| match record.get(&field.name) {
                Some(Value::Int(value)) => Some(*value),
                _ => None,
            });
        out.push((
            record_index,
            DropEntry {
                rate: *rate,
                min_amount,
                path: prefix.field(&rate_field.name),
                item: drop_item_label(fields, record),
            },
        ));
    }
    for field in fields {
        if field.role(&Role::DropRate) {
            continue;
        }
        let Some(value) = record.get(&field.name) else {
            continue;
        };
        let path = prefix.field(&field.name);
        match &field.ty {
            FieldType::Struct(subfields) => {
                if let Value::Struct(inner) = value {
                    collect_drops(subfields, inner, &path, record_index, out);
                }
            }
            FieldType::List { item, .. } => {
                if let Value::List(values) = value
                    && let FieldType::Struct(subfields) = item.as_ref()
                {
                    for (index, element) in values.iter().enumerate() {
                        if let Value::Struct(inner) = element {
                            collect_drops(subfields, inner, &path.index(index), record_index, out);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn drop_item_label(fields: &[Field], record: &Record) -> Option<String> {
    let field = fields
        .iter()
        .find(|field| field.role(&Role::Ref))
        .or_else(|| fields.iter().find(|field| field.reference.is_some()))?;
    let value = record.get(&field.name)?;
    match value {
        Value::Ref(RefValue::Key(key)) => Some(format!("`{key}`")),
        Value::Ref(RefValue::Dangling(id)) => Some(format!("id {id}")),
        Value::Ref(RefValue::None) => None,
        Value::Int(0) => None,
        Value::Int(id) => Some(id.to_string()),
        _ => None,
    }
}

fn validate_orphan_attached(project: &Project, problems: &mut Vec<Problem>) {
    // Standalone records of an attached table live in `project.tables` (the
    // loader keeps them so nothing is lost).
    for (table, records) in &project.tables {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        if schema.attach_to.is_none() {
            continue;
        }
        for (record_key, record) in records {
            validate_orphan_standalone_record(project, schema, table, record_key, record, problems);
        }
    }

    // Attached records stored inside the owner map whose owner was deleted.
    for (table, by_owner) in &project.attached {
        let Some(schema) = project.schemas.get(table) else {
            continue;
        };
        let Some(attachment) = &schema.attach_to else {
            continue;
        };
        for (owner_key, records) in by_owner {
            if records.is_empty() {
                continue;
            }
            let owner_exists = project
                .tables
                .get(&attachment.table)
                .is_some_and(|owners| owners.contains_key(owner_key));
            if !owner_exists {
                for (index, _record) in records.iter().enumerate() {
                    let location = Origin::Attached {
                        owner_table: attachment.table.clone(),
                        owner_key: owner_key.clone(),
                        table: table.clone(),
                        index,
                    }
                    .location(&FieldPath::default());
                    push(
                        problems,
                        Severity::Warning,
                        ORPHAN_ATTACHED,
                        location,
                        format!(
                            "attached record has no owner `{owner_key}` in `{}` table",
                            attachment.table
                        ),
                    );
                }
            }
        }
    }
}

fn validate_orphan_standalone_record(
    project: &Project,
    schema: &Schema,
    table: &str,
    record_key: &Key,
    record: &Record,
    problems: &mut Vec<Problem>,
) {
    let Some(attachment) = &schema.attach_to else {
        return;
    };
    let owner_field = owner_field_name(schema);
    let owner_key = owner_field
        .and_then(|name| match record.get(name) {
            Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
            _ => None,
        })
        .unwrap_or_else(|| record_key.clone());
    let owner_exists = project
        .tables
        .get(&attachment.table)
        .is_some_and(|owners| owners.contains_key(&owner_key));
    if !owner_exists {
        let path = owner_field.map(FieldPath::new).unwrap_or_default();
        let location = Origin::Record {
            table: table.to_owned(),
            key: record_key.clone(),
        }
        .location(&path);
        push(
            problems,
            Severity::Warning,
            ORPHAN_ATTACHED,
            location,
            format!(
                "attached record has no owner `{owner_key}` in `{}` table",
                attachment.table
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map_model::{
        GraphicRow, GraphicTile, GridRow, GridTile, entity_record, set_map_name, set_map_size,
    };
    use crate::project::blank_record;
    use crate::schema::presets;

    fn key(name: &str) -> Key {
        Key::new(name).unwrap()
    }

    fn map_schema() -> Schema {
        presets::load_table(presets::DEFAULT_PRESET, "maps").unwrap()
    }

    fn empty_map(width: i32, height: i32) -> MapDocument {
        let schema = map_schema();
        let mut document = MapDocument::empty(&schema);
        set_map_name(&mut document, &schema, "Test");
        set_map_size(&mut document, &schema, width, height);
        document
    }

    fn push_spawn(map: &mut MapDocument, x: i32, y: i32, npc: RefValue) {
        let schema = map_schema();
        map.entity_layers
            .entry("spawns".into())
            .or_default()
            .push(entity_record(
                &schema,
                "spawns",
                &[
                    ("x", Value::Int(i64::from(x))),
                    ("y", Value::Int(i64::from(y))),
                    ("npc", Value::Ref(npc)),
                ],
            ));
    }

    fn push_item(map: &mut MapDocument, x: i32, y: i32, item: RefValue) {
        let schema = map_schema();
        map.entity_layers
            .entry("chests".into())
            .or_default()
            .push(entity_record(
                &schema,
                "chests",
                &[
                    ("x", Value::Int(i64::from(x))),
                    ("y", Value::Int(i64::from(y))),
                    ("item", Value::Ref(item)),
                ],
            ));
    }

    fn push_warp(
        map: &mut MapDocument,
        x: i32,
        y: i32,
        destination: RefValue,
        destination_x: i32,
        destination_y: i32,
        level_required: i32,
    ) {
        let schema = map_schema();
        let mut to = Record::new();
        to.insert("map".into(), Value::Ref(destination));
        to.insert("x".into(), Value::Int(i64::from(destination_x)));
        to.insert("y".into(), Value::Int(i64::from(destination_y)));
        map.entity_layers
            .entry("warps".into())
            .or_default()
            .push(entity_record(
                &schema,
                "warps",
                &[
                    ("x", Value::Int(i64::from(x))),
                    ("y", Value::Int(i64::from(y))),
                    ("to", Value::Struct(to)),
                    ("level_required", Value::Int(i64::from(level_required))),
                ],
            ));
    }

    fn push_sign(map: &mut MapDocument, x: i32, y: i32, data: &str) {
        let schema = map_schema();
        map.entity_layers
            .entry("signs".into())
            .or_default()
            .push(entity_record(
                &schema,
                "signs",
                &[
                    ("x", Value::Int(i64::from(x))),
                    ("y", Value::Int(i64::from(y))),
                    ("string_data", Value::Str(data.to_owned())),
                ],
            ));
    }

    fn project() -> Project {
        Project::from_preset("0.3.x", "Validation").unwrap()
    }

    fn problems(project: &Project) -> Vec<Problem> {
        let refs = RefIndex::build(project);
        validate(project, &refs)
    }

    fn codes(project: &Project) -> Vec<&'static str> {
        problems(project).into_iter().map(|p| p.code).collect()
    }

    fn insert_item(project: &mut Project, key_name: &str, name: &str) -> Record {
        let schema = project.schema("items").unwrap().clone();
        let mut record = blank_record(&schema);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        project.insert_record("items", key(key_name), record.clone());
        record
    }

    #[test]
    fn dangling_reference_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Broken".to_owned()));
        item.insert(
            "class_requirement".to_owned(),
            Value::Ref(RefValue::Dangling(7)),
        );
        project.insert_record("items", key("broken"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == DANGLING_REF)
            .expect("dangling-ref problem");
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.location,
            Location::Record {
                table: "items".into(),
                key: key("broken"),
                path: FieldPath::new("class_requirement"),
            }
        );
    }

    #[test]
    fn reference_to_a_broken_record_says_the_file_cannot_be_read() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Broken".to_owned()));
        item.insert(
            "class_requirement".to_owned(),
            Value::Ref(RefValue::Key(key("ghost_class"))),
        );
        project.insert_record("items", key("broken"), item);
        project.broken_files.insert(
            "classes/ghost_class.toml".to_owned(),
            crate::project::BrokenFile {
                path: "classes/ghost_class.toml".to_owned(),
                message: "bad toml".to_owned(),
                line: Some(3),
                merge_conflict: false,
            },
        );
        let found = problems(&project);
        assert!(
            !found.iter().any(|p| p.code == MISSING_REF),
            "a broken record is not reported as missing: {found:?}"
        );
        let problem = found
            .iter()
            .find(|p| p.code == UNREADABLE_REF)
            .expect("unreadable-ref problem");
        assert!(
            problem.message.contains("can't be read"),
            "{}",
            problem.message
        );
        let broken = found
            .iter()
            .find(|p| p.code == BROKEN_FILE)
            .expect("broken-file problem");
        assert!(matches!(&broken.location, Location::File { path } if path.ends_with(":3")));
    }

    #[test]
    fn missing_reference_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Broken".to_owned()));
        item.insert(
            "class_requirement".to_owned(),
            Value::Ref(RefValue::Key(key("ghost_class"))),
        );
        project.insert_record("items", key("broken"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == MISSING_REF)
            .expect("missing-ref problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("ghost_class"));
    }

    #[test]
    fn value_out_of_bounds_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Strong".to_owned()));
        item.insert("str".to_owned(), Value::Int(999));
        project.insert_record("items", key("strong"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == VALUE_OUT_OF_BOUNDS)
            .expect("value-out-of-bounds problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("999"));
    }

    #[test]
    fn value_out_of_game_range_is_a_warning_naming_field_and_range() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Hot".to_owned()));
        item.insert("element_damage".to_owned(), Value::Int(150));
        item.insert("level_requirement".to_owned(), Value::Int(300));
        project.insert_record("items", key("hot"), item);
        let found = problems(&project);
        let damage = found
            .iter()
            .find(|problem| {
                matches!(
                    &problem.location,
                    Location::Record { path, .. } if path.as_str() == "element_damage"
                )
            })
            .expect("element_damage warning");
        assert_eq!(damage.severity, Severity::Warning);
        assert_eq!(damage.code, VALUE_OUT_OF_RANGE);
        assert!(
            damage.message.contains("Element damage"),
            "{}",
            damage.message
        );
        assert!(damage.message.contains("150"), "{}", damage.message);
        assert!(damage.message.contains("0..=100"), "{}", damage.message);
        let level = found
            .iter()
            .find(|problem| {
                matches!(
                    &problem.location,
                    Location::Record { path, .. } if path.as_str() == "level_requirement"
                )
            })
            .expect("level warning");
        assert_eq!(level.severity, Severity::Warning);
        assert_eq!(level.code, VALUE_OUT_OF_RANGE);
        assert!(
            level.message.contains("Level requirement"),
            "{}",
            level.message
        );
        assert!(level.message.contains("300"), "{}", level.message);
        assert!(level.message.contains("0..=253"), "{}", level.message);
    }

    #[test]
    fn unknown_enum_value_is_an_error() {
        let mut project = project();
        let schema = project.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Odd".to_owned()));
        item.insert("type".to_owned(), Value::Int(0));
        project.insert_record("items", key("odd"), item);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == UNKNOWN_ENUM_VALUE)
            .expect("unknown-enum-value problem");
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.location,
            Location::Record {
                table: "items".into(),
                key: key("odd"),
                path: FieldPath::new("type"),
            }
        );
    }

    #[test]
    fn list_size_is_an_error() {
        let mut project = project();
        let schema = project.schema("inns").unwrap().clone();
        let mut inn = blank_record(&schema);
        inn.insert("name".to_owned(), Value::Str("Crowded".to_owned()));
        inn.insert(
            "questions".to_owned(),
            Value::List(vec![Value::Struct(Record::new()); 4]),
        );
        project.insert_record("inns", key("crowded"), inn);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == LIST_SIZE)
            .expect("list-size problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("4"));
    }

    #[test]
    fn warp_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        push_warp(&mut map, 11, 0, RefValue::None, 0, 0, 0);
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == WARP_OFF_MAP)
            .expect("warp-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.location,
            Location::Map {
                key: key("test_map"),
                x: Some(11),
                y: Some(0),
                path: FieldPath::new("warps[11,0]"),
            }
        );
    }

    #[test]
    fn warp_target_off_map_is_an_error() {
        let mut project = project();
        let destination = empty_map(5, 5);
        project.insert_map_document(key("destination"), destination);
        let mut map = empty_map(10, 10);
        push_warp(&mut map, 3, 2, RefValue::Key(key("destination")), 6, 2, 0);
        project.insert_map_document(key("origin"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == WARP_TARGET_OFF_MAP)
            .expect("warp-target-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
        assert!(problem.message.contains("destination"));
    }

    #[test]
    fn warp_target_blocked_is_a_warning() {
        let mut project = project();
        let mut destination = empty_map(5, 5);
        destination
            .grid_layers
            .get_mut("specs")
            .expect("specs grid")
            .rows
            .push(GridRow {
                y: 2,
                tiles: vec![GridTile {
                    x: 3,
                    value: Value::Enum("wall".into()),
                }],
            });
        project.insert_map_document(key("destination"), destination);
        let mut map = empty_map(10, 10);
        push_warp(&mut map, 1, 1, RefValue::Key(key("destination")), 3, 2, 0);
        project.insert_map_document(key("origin"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == WARP_TARGET_BLOCKED)
            .expect("warp-target-blocked problem");
        assert_eq!(problem.severity, Severity::Warning);
        assert_eq!(
            problem.message,
            "warp lands on `destination` (3, 2), which is blocked by a wall"
        );
        assert_eq!(
            problem.location,
            map_location(
                &key("origin"),
                Some(1),
                Some(1),
                &FieldPath::new("warps[1,1]")
            )
        );
    }

    #[test]
    fn blocked_warp_landings_group_per_source_map_and_landing_tile() {
        let mut project = project();
        let mut destination = empty_map(8, 8);
        destination
            .grid_layers
            .get_mut("specs")
            .expect("specs grid")
            .rows
            .push(GridRow {
                y: 2,
                tiles: vec![
                    GridTile {
                        x: 3,
                        value: Value::Enum("wall".into()),
                    },
                    GridTile {
                        x: 4,
                        value: Value::Enum("chair_down".into()),
                    },
                ],
            });
        project.insert_map_document(key("destination"), destination);
        let mut source_a = empty_map(10, 10);
        push_warp(
            &mut source_a,
            1,
            1,
            RefValue::Key(key("destination")),
            3,
            2,
            0,
        );
        push_warp(
            &mut source_a,
            2,
            1,
            RefValue::Key(key("destination")),
            3,
            2,
            0,
        );
        push_warp(
            &mut source_a,
            5,
            5,
            RefValue::Key(key("destination")),
            3,
            2,
            0,
        );
        push_warp(
            &mut source_a,
            6,
            6,
            RefValue::Key(key("destination")),
            4,
            2,
            0,
        );
        project.insert_map_document(key("source_a"), source_a);
        let mut source_b = empty_map(10, 10);
        push_warp(
            &mut source_b,
            4,
            4,
            RefValue::Key(key("destination")),
            3,
            2,
            0,
        );
        project.insert_map_document(key("source_b"), source_b);
        let found = problems(&project);
        let blocked: Vec<&Problem> = found
            .iter()
            .filter(|p| p.code == WARP_TARGET_BLOCKED)
            .collect();
        assert_eq!(blocked.len(), 3, "{blocked:#?}");
        let a_wall = blocked
            .iter()
            .find(|p| matches!(&p.location, Location::Map { key: map_key, .. } if map_key == &key("source_a")) && p.message.contains("(3, 2)"))
            .expect("source_a wall landing");
        assert_eq!(
            a_wall.message,
            "3 warps land on `destination` (3, 2), which is blocked by a wall"
        );
        assert_eq!(
            a_wall.location,
            map_location(
                &key("source_a"),
                Some(1),
                Some(1),
                &FieldPath::new("warps[1,1]")
            ),
            "grouped warning sits at the first warp"
        );
        let a_chair = blocked
            .iter()
            .find(|p| matches!(&p.location, Location::Map { key: map_key, .. } if map_key == &key("source_a")) && p.message.contains("(4, 2)"))
            .expect("source_a chair landing");
        assert_eq!(
            a_chair.message,
            "warp lands on `destination` (4, 2), which is blocked by a chair"
        );
        assert_eq!(
            a_chair.location,
            map_location(
                &key("source_a"),
                Some(6),
                Some(6),
                &FieldPath::new("warps[6,6]")
            )
        );
        let b_wall = blocked
            .iter()
            .find(|p| matches!(&p.location, Location::Map { key: map_key, .. } if map_key == &key("source_b")))
            .expect("source_b wall landing");
        assert_eq!(
            b_wall.message,
            "warp lands on `destination` (3, 2), which is blocked by a wall"
        );
    }

    #[test]
    fn warp_landing_on_a_warp_tile_is_not_reported() {
        let mut project = project();
        let mut destination = empty_map(8, 8);
        push_warp(&mut destination, 4, 4, RefValue::None, 0, 0, 0);
        project.insert_map_document(key("destination"), destination);
        let mut map = empty_map(10, 10);
        push_warp(&mut map, 1, 1, RefValue::Key(key("destination")), 4, 4, 0);
        project.insert_map_document(key("origin"), map);
        let found = problems(&project);
        assert!(
            found.is_empty(),
            "landing on a warp is intentional everywhere: {found:#?}"
        );
    }

    #[test]
    fn spawn_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        push_spawn(&mut map, 11, 2, RefValue::None);
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == SPAWN_OFF_MAP)
            .expect("spawn-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
    }

    #[test]
    fn sign_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        push_sign(&mut map, 2, 11, "SignMessage");
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == SIGN_OFF_MAP)
            .expect("sign-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
    }

    #[test]
    fn chest_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        push_item(&mut map, 2, -1, RefValue::None);
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == CHEST_OFF_MAP)
            .expect("chest-off-map problem");
        assert_eq!(problem.severity, Severity::Error);
    }

    #[test]
    fn entity_requires_grid_flag_and_optional_keys() {
        let mut project = project();
        let schema = map_schema();
        let mut map = empty_map(10, 10);
        push_item(&mut map, 2, 3, RefValue::None);
        map.entity_layers
            .entry("doors".into())
            .or_default()
            .push(entity_record(
                &schema,
                "doors",
                &[
                    ("x", Value::Int(2)),
                    ("y", Value::Int(4)),
                    ("key", Value::Int(0)),
                ],
            ));
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let requires: Vec<&Problem> = found
            .iter()
            .filter(|problem| problem.code == ENTITY_REQUIRES)
            .collect();
        assert_eq!(requires.len(), 1, "{found:?}");
        assert_eq!(requires[0].severity, Severity::Warning);
        assert_eq!(
            requires[0].location,
            Location::Map {
                key: key("test_map"),
                x: Some(2),
                y: Some(3),
                path: FieldPath::new("chests[0]"),
            }
        );
        assert_eq!(
            requires[0].message,
            "1 chest item at (2,3) has no Chest spec under it"
        );
        assert!(
            !found.iter().any(|problem| problem.code == MISSING_REF),
            "a keyless door is valid: {found:?}"
        );

        let mut map = project.map_documents[&key("test_map")].clone();
        map.grid_layers
            .get_mut("specs")
            .expect("specs grid")
            .rows
            .push(GridRow {
                y: 3,
                tiles: vec![GridTile {
                    x: 2,
                    value: Value::Enum("chest".into()),
                }],
            });
        project.insert_map_document(key("test_map"), map);
        assert!(
            !codes(&project).contains(&ENTITY_REQUIRES),
            "a Chest spec under the item spawn satisfies the rule"
        );
    }

    #[test]
    fn entity_requires_groups_per_tile_and_skips_off_map_tiles() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        push_item(&mut map, 2, 3, RefValue::None);
        push_item(&mut map, 2, 3, RefValue::None);
        push_item(&mut map, 2, 4, RefValue::None);
        push_item(&mut map, -1, 3, RefValue::None);
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let requires: Vec<&Problem> = found
            .iter()
            .filter(|problem| problem.code == ENTITY_REQUIRES)
            .collect();
        assert_eq!(requires.len(), 2, "{requires:?}");
        assert!(
            requires
                .iter()
                .all(|problem| problem.severity == Severity::Warning)
        );
        let messages: Vec<&str> = requires
            .iter()
            .map(|problem| problem.message.as_str())
            .collect();
        assert!(
            messages.contains(&"2 chest items at (2,3) have no Chest spec under them"),
            "{messages:?}"
        );
        assert!(
            messages.contains(&"1 chest item at (2,4) has no Chest spec under it"),
            "{messages:?}"
        );
        assert!(
            found.iter().any(|problem| problem.code == CHEST_OFF_MAP),
            "off-map chest still reports its off-map error"
        );
        assert!(
            !requires
                .iter()
                .any(|problem| { matches!(problem.location, Location::Map { x: Some(-1), .. }) }),
            "off-map tiles do not also get an entity-requires warning"
        );
    }

    #[test]
    fn tile_off_map_is_an_error() {
        let mut project = project();
        let mut map = empty_map(10, 10);
        map.graphic_layers
            .get_mut("ground")
            .unwrap()
            .rows
            .push(GraphicRow {
                y: 3,
                tiles: vec![GraphicTile { x: 11, graphic: 5 }],
            });
        map.grid_layers
            .get_mut("specs")
            .unwrap()
            .rows
            .push(GridRow {
                y: 11,
                tiles: vec![GridTile {
                    x: 2,
                    value: Value::Enum("wall".into()),
                }],
            });
        project.insert_map_document(key("test_map"), map);
        let found = problems(&project);
        let tile_problems: Vec<&Problem> =
            found.iter().filter(|p| p.code == TILE_OFF_MAP).collect();
        assert_eq!(tile_problems.len(), 2);
        assert!(tile_problems.iter().all(|p| p.severity == Severity::Error));
    }

    #[test]
    fn behavior_target_missing_is_a_warning() {
        let mut project = project();
        let schema = project.schema("npcs").unwrap().clone();
        let mut npc = blank_record(&schema);
        npc.insert("name".to_owned(), Value::Str("Empty Shop".to_owned()));
        npc.insert("type".to_owned(), Value::Enum("Shop".to_owned()));
        npc.insert("behavior_id".to_owned(), Value::Ref(RefValue::None));
        project.insert_record("npcs", key("empty_shop"), npc);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == BEHAVIOR_TARGET_MISSING)
            .expect("behavior-target-missing problem");
        assert_eq!(problem.severity, Severity::Warning);
        assert!(problem.message.contains("shops"));
    }

    #[test]
    fn quest_npc_behavior_id_does_not_need_a_matching_quest() {
        let mut project = project();
        let schema = project.schema("npcs").unwrap().clone();
        for (name, value) in [
            ("raw_id", Value::Ref(RefValue::Dangling(11))),
            (
                "named_missing",
                Value::Ref(RefValue::Key(key("ghost_quest"))),
            ),
        ] {
            let mut npc = blank_record(&schema);
            npc.insert("name".to_owned(), Value::Str(name.to_owned()));
            npc.insert("type".to_owned(), Value::Enum("Quest".to_owned()));
            npc.insert("behavior_id".to_owned(), value);
            project.insert_record("npcs", key(name), npc);
        }
        let found = problems(&project);
        assert!(
            !found.iter().any(|problem| {
                matches!(problem.code, DANGLING_REF | MISSING_REF)
                    && matches!(
                        &problem.location,
                        Location::Record { table, .. } if table == "npcs"
                    )
            }),
            "quest behavior ids are free rule ids: {found:?}"
        );
    }

    #[test]
    fn primitive_list_element_dangling_reference_is_reported() {
        let mut project = project();
        let schema = project.schema("skill_masters").unwrap().clone();
        let mut master = blank_record(&schema);
        master.insert("name".to_owned(), Value::Str("Trainer".to_owned()));
        let mut row = Record::new();
        row.insert(
            "skill_requirements".to_owned(),
            Value::List(vec![
                Value::Ref(RefValue::Dangling(99)),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::None),
            ]),
        );
        master.insert("skills".to_owned(), Value::List(vec![Value::Struct(row)]));
        project.insert_record("skill_masters", key("trainer"), master);
        let found = problems(&project);
        let dangling = found
            .iter()
            .find(|problem| problem.code == DANGLING_REF)
            .unwrap_or_else(|| panic!("expected dangling element reference: {found:?}"));
        assert!(matches!(
            &dangling.location,
            Location::Record { table, path, .. }
                if table == "skill_masters"
                    && path.as_str() == "skills[0].skill_requirements[0]"
        ));
    }

    #[test]
    fn non_behavior_field_referencing_quests_still_reports_dangling() {
        let mut project = project();
        let mut schema = project.schema("npcs").unwrap().clone();
        let field = schema
            .fields
            .iter_mut()
            .find(|field| field.name == "behavior_id")
            .expect("behavior field");
        field.roles.retain(|role| *role != Role::BehaviorId);
        project.schemas.insert("npcs".to_owned(), schema.clone());
        let mut npc = blank_record(&schema);
        npc.insert("name".to_owned(), Value::Str("Not a behavior".to_owned()));
        npc.insert("type".to_owned(), Value::Enum("Quest".to_owned()));
        npc.insert("behavior_id".to_owned(), Value::Ref(RefValue::Dangling(11)));
        project.insert_record("npcs", key("not_behavior"), npc);
        let found = problems(&project);
        assert!(
            found.iter().any(|problem| {
                problem.code == DANGLING_REF
                    && matches!(
                        &problem.location,
                        Location::Record { table, path, .. }
                            if table == "npcs" && path.as_str() == "behavior_id"
                    )
            }),
            "a quest reference without the behavior_id role is still dangling: {found:?}"
        );
    }

    #[test]
    fn quest_npc_without_a_behavior_id_still_reports_missing_target() {
        let mut project = project();
        let schema = project.schema("npcs").unwrap().clone();
        let mut npc = blank_record(&schema);
        npc.insert("name".to_owned(), Value::Str("Blank Quest NPC".to_owned()));
        npc.insert("type".to_owned(), Value::Enum("Quest".to_owned()));
        npc.insert("behavior_id".to_owned(), Value::Ref(RefValue::None));
        project.insert_record("npcs", key("blank_quest_npc"), npc);
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == BEHAVIOR_TARGET_MISSING)
            .expect("emptiness is still reported");
        assert!(problem.message.contains("quests"));
    }

    #[test]
    fn unreachable_drops_are_info() {
        let mut project = project();
        insert_item(&mut project, "gold", "Gold");
        insert_item(&mut project, "coin", "Coin");
        insert_item(&mut project, "bone", "Bone");
        let npc_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();
        project.insert_record("npcs", key("goblin"), {
            let mut npc = blank_record(&npc_schema);
            npc.insert("name".to_owned(), Value::Str("Goblin".to_owned()));
            npc
        });
        let mut drops = blank_record(&drops_schema);
        drops.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(key("goblin"))),
        );
        let drop_row = |item: &str, rate: i64| {
            let mut row = Record::new();
            row.insert("item_id".to_owned(), Value::Ref(RefValue::Key(key(item))));
            row.insert("min_amount".to_owned(), Value::Int(1));
            row.insert("max_amount".to_owned(), Value::Int(1));
            row.insert("rate".to_owned(), Value::Int(rate));
            Value::Struct(row)
        };
        drops.insert(
            "drops".to_owned(),
            Value::List(vec![
                drop_row("gold", 54_400),
                drop_row("coin", 20_000),
                drop_row("bone", 5_000),
            ]),
        );
        project.set_attached("drops", &key("goblin"), vec![drops]);
        let found = problems(&project);
        let unreachable: Vec<&Problem> = found
            .iter()
            .filter(|p| p.code == UNREACHABLE_DROP)
            .collect();
        assert_eq!(unreachable.len(), 2);
        assert!(unreachable.iter().all(|p| p.severity == Severity::Info));
        assert_eq!(
            unreachable[0].message,
            "drop 2 (item `coin`) drops at 15.00% instead of 31.25%: the rows above already use 85.00%"
        );
        assert_eq!(
            unreachable[0].location,
            Location::Attached {
                owner_table: "npcs".into(),
                owner_key: key("goblin"),
                table: "drops".into(),
                index: 0,
                path: FieldPath::new("drops[1].rate"),
            }
        );
        assert_eq!(
            unreachable[1].message,
            "drop 3 (item `bone`) never drops: earlier drops already cover 100%"
        );
        assert_eq!(
            unreachable[1].location,
            Location::Attached {
                owner_table: "npcs".into(),
                owner_key: key("goblin"),
                table: "drops".into(),
                index: 0,
                path: FieldPath::new("drops[2].rate"),
            }
        );
    }

    #[test]
    fn zero_chance_and_zero_minimum_drop_rows_are_reported() {
        let mut project = project();
        insert_item(&mut project, "gold", "Gold");
        insert_item(&mut project, "coin", "Coin");
        let npc_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();
        project.insert_record("npcs", key("goblin"), {
            let mut npc = blank_record(&npc_schema);
            npc.insert("name".to_owned(), Value::Str("Goblin".to_owned()));
            npc
        });
        let mut drops = blank_record(&drops_schema);
        drops.insert(
            "npc_id".to_owned(),
            Value::Ref(RefValue::Key(key("goblin"))),
        );
        let row = |item: &str, min: i64, rate: i64| {
            let mut row = Record::new();
            row.insert("item_id".to_owned(), Value::Ref(RefValue::Key(key(item))));
            row.insert("min_amount".to_owned(), Value::Int(min));
            row.insert("max_amount".to_owned(), Value::Int(min));
            row.insert("rate".to_owned(), Value::Int(rate));
            Value::Struct(row)
        };
        drops.insert(
            "drops".to_owned(),
            Value::List(vec![row("coin", 1, 0), row("gold", 0, 100)]),
        );
        project.set_attached("drops", &key("goblin"), vec![drops]);
        let found = problems(&project);
        let messages: Vec<&str> = found
            .iter()
            .filter(|p| p.code == UNREACHABLE_DROP)
            .map(|p| p.message.as_str())
            .collect();
        assert_eq!(
            messages,
            [
                "drop 1 (item `coin`) never drops: its chance is 0",
                "drop 2 (item `gold`) never drops: its minimum amount is 0"
            ]
        );
    }

    #[test]
    fn orphan_attached_record_is_a_warning() {
        let mut project = project();
        let drops_schema = project.schema("drops").unwrap().clone();
        project.insert_record("drops", key("missing_npc"), blank_record(&drops_schema));
        let found = problems(&project);
        let problem = found
            .iter()
            .find(|p| p.code == ORPHAN_ATTACHED)
            .expect("orphan-attached problem");
        assert_eq!(problem.severity, Severity::Warning);
    }

    #[test]
    fn problems_are_sorted_by_location() {
        let mut project = project();
        insert_item(&mut project, "z_item", "Z");
        insert_item(&mut project, "a_item", "A");
        let schema = project.schema("items").unwrap().clone();
        let mut z = blank_record(&schema);
        z.insert("name".to_owned(), Value::Str("Z".into()));
        z.insert("str".to_owned(), Value::Int(999));
        project.insert_record("items", key("z_item"), z);
        let mut a = blank_record(&schema);
        a.insert("name".to_owned(), Value::Str("A".into()));
        a.insert("str".to_owned(), Value::Int(999));
        project.insert_record("items", key("a_item"), a);
        let found = problems(&project);
        let locations: Vec<&Location> = found.iter().map(|p| &p.location).collect();
        let mut sorted = locations.clone();
        sorted.sort();
        assert_eq!(locations, sorted);
        assert_eq!(codes(&project).len(), 2);
    }

    fn setup_incremental_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Incremental").unwrap();
        let item_schema = project.schema("items").unwrap().clone();
        let class_schema = project.schema("classes").unwrap().clone();
        let shop_schema = project.schema("shops").unwrap().clone();
        let npc_schema = project.schema("npcs").unwrap().clone();
        let drops_schema = project.schema("drops").unwrap().clone();

        for index in 0..3 {
            let mut class = blank_record(&class_schema);
            class.insert("name".to_owned(), Value::Str(format!("Class {index}")));
            project.insert_record("classes", key(&format!("class_{index}")), class);

            let mut item = blank_record(&item_schema);
            item.insert("name".to_owned(), Value::Str(format!("Item {index}")));
            item.insert(
                "class_requirement".to_owned(),
                Value::Ref(RefValue::Key(key(&format!("class_{index}")))),
            );
            project.insert_record("items", key(&format!("item_{index}")), item);
        }
        for index in 0..2 {
            let mut shop = blank_record(&shop_schema);
            shop.insert("name".to_owned(), Value::Str(format!("Shop {index}")));
            shop.insert(
                "trades".to_owned(),
                Value::List(vec![Value::Struct({
                    let mut row = Record::new();
                    row.insert(
                        "item_id".to_owned(),
                        Value::Ref(RefValue::Key(key(&format!("item_{index}")))),
                    );
                    row.insert("buy_price".to_owned(), Value::Int(10));
                    row.insert("sell_price".to_owned(), Value::Int(5));
                    row.insert("max_amount".to_owned(), Value::Int(1));
                    row
                })]),
            );
            project.insert_record("shops", key(&format!("shop_{index}")), shop);

            let mut npc = blank_record(&npc_schema);
            npc.insert("name".to_owned(), Value::Str(format!("NPC {index}")));
            npc.insert("type".to_owned(), Value::Enum("Shop".to_owned()));
            npc.insert(
                "behavior_id".to_owned(),
                Value::Ref(RefValue::Key(key(&format!("shop_{index}")))),
            );
            project.insert_record("npcs", key(&format!("npc_{index}")), npc);
        }

        let mut drop = blank_record(&drops_schema);
        drop.insert("npc_id".to_owned(), Value::Ref(RefValue::Key(key("npc_0"))));
        let drop_row = |item: &str, rate: i64| {
            let mut row = Record::new();
            row.insert("item_id".to_owned(), Value::Ref(RefValue::Key(key(item))));
            row.insert("min_amount".to_owned(), Value::Int(1));
            row.insert("max_amount".to_owned(), Value::Int(1));
            row.insert("rate".to_owned(), Value::Int(rate));
            Value::Struct(row)
        };
        drop.insert(
            "drops".to_owned(),
            Value::List(vec![drop_row("item_0", 40_000), drop_row("item_1", 40_000)]),
        );
        project.set_attached("drops", &key("npc_0"), vec![drop]);

        for index in 0..3 {
            let mut map = empty_map(10, 10);
            if index == 0 {
                push_spawn(&mut map, 11, 1, RefValue::Key(key("npc_0")));
            }
            if index == 1 {
                push_item(&mut map, 3, 3, RefValue::Key(key("item_0")));
            }
            if index == 2 {
                push_warp(&mut map, 2, 2, RefValue::Key(key("map_0")), 12, 2, 0);
            }
            project.insert_map_document(key(&format!("map_{index}")), map);
        }
        project
    }

    fn record_blank(project: &Project, table: &str) -> Record {
        blank_record(project.schema(table).unwrap())
    }

    #[test]
    fn incremental_validation_matches_full_validate_after_random_edits() {
        use crate::edit::{Command, RecordRef};

        let mut project = setup_incremental_project();
        let mut refs = RefIndex::build(&project);
        let mut incremental = validate(&project, &refs);
        assert_eq!(incremental, validate(&project, &refs));
        let item_keys: Vec<Key> = (0..3).map(|i| key(&format!("item_{i}"))).collect();
        let class_keys: Vec<Key> = (0..3).map(|i| key(&format!("class_{i}"))).collect();
        let shop_keys: Vec<Key> = (0..2).map(|i| key(&format!("shop_{i}"))).collect();
        let npc_keys: Vec<Key> = (0..2).map(|i| key(&format!("npc_{i}"))).collect();
        let map_keys: Vec<Key> = (0..3).map(|i| key(&format!("map_{i}"))).collect();
        let names = ["", "A", "B", "NPC 0", "Item 0", "Same"];

        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |bound: usize| -> usize {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            ((state >> 33) as usize) % bound
        };

        for step in 0..180 {
            let changed: RecordRef = match next(8) {
                0 => {
                    // Rename an item; names are free-form and not validated.
                    let item_key = item_keys[next(item_keys.len())].clone();
                    let target = RecordRef::new("items", item_key);
                    let old =
                        crate::edit::value_at(&project, &target, &FieldPath::new("name")).unwrap();
                    let new = Value::Str(names[next(names.len())].to_owned());
                    let command = Command::SetValue {
                        target: target.clone(),
                        path: FieldPath::new("name"),
                        old,
                        new,
                    };
                    command.validate(&project).unwrap();
                    command.apply(&mut project, &mut refs).unwrap();
                    target
                }
                1 => {
                    // Change an item's class reference to another, missing, or dangling id.
                    let item_key = item_keys[next(item_keys.len())].clone();
                    let target = RecordRef::new("items", item_key);
                    let path = FieldPath::new("class_requirement");
                    let old = crate::edit::value_at(&project, &target, &path).unwrap();
                    let new = match next(4) {
                        0 => Value::Ref(RefValue::Key(class_keys[next(class_keys.len())].clone())),
                        1 => Value::Ref(RefValue::Key(key("ghost_class"))),
                        2 => Value::Ref(RefValue::Dangling(7)),
                        _ => Value::Ref(RefValue::None),
                    };
                    let command = Command::SetValue {
                        target: target.clone(),
                        path,
                        old,
                        new,
                    };
                    command.validate(&project).unwrap();
                    command.apply(&mut project, &mut refs).unwrap();
                    target
                }
                2 => {
                    // Change an NPC's polymorphic behaviour reference.
                    let npc_key = npc_keys[next(npc_keys.len())].clone();
                    let target = RecordRef::new("npcs", npc_key);
                    let path = FieldPath::new("behavior_id");
                    let old = crate::edit::value_at(&project, &target, &path).unwrap();
                    let new = match next(4) {
                        0 => Value::Ref(RefValue::Key(shop_keys[next(shop_keys.len())].clone())),
                        1 => Value::Ref(RefValue::Key(key("ghost_shop"))),
                        2 => Value::Ref(RefValue::Dangling(9)),
                        _ => Value::Ref(RefValue::None),
                    };
                    let command = Command::SetValue {
                        target: target.clone(),
                        path,
                        old,
                        new,
                    };
                    command.validate(&project).unwrap();
                    command.apply(&mut project, &mut refs).unwrap();
                    target
                }
                3 => {
                    // Toggle a class record's existence (affects items referencing it).
                    let class_key = class_keys[next(class_keys.len())].clone();
                    let target = RecordRef::new("classes", class_key.clone());
                    if project
                        .tables
                        .get("classes")
                        .is_some_and(|records| records.contains_key(&class_key))
                    {
                        let old = project
                            .tables
                            .get("classes")
                            .and_then(|records| records.get(&class_key))
                            .cloned();
                        project.remove_record("classes", &class_key);
                        refs.update_record("classes", &class_key, old.as_ref(), None);
                    } else {
                        let mut record = record_blank(&project, "classes");
                        record.insert(
                            "name".to_owned(),
                            Value::Str(format!("Class {}", next(100))),
                        );
                        project.insert_record("classes", class_key.clone(), record.clone());
                        refs.update_record("classes", &class_key, None, Some(&record));
                    }
                    target
                }
                4 => {
                    // Edit an attached drop row's rate/item through a command.
                    let npc_key = key("npc_0");
                    let target = RecordRef::new("npcs", npc_key);
                    let has_drops = project
                        .attached
                        .get("drops")
                        .and_then(|owners| owners.get(&target.key))
                        .is_some_and(|records| !records.is_empty());
                    if has_drops {
                        let path = FieldPath::new("drops[0].drops[0].rate");
                        if crate::edit::value_at(&project, &target, &path).is_ok() {
                            let old = crate::edit::value_at(&project, &target, &path).unwrap();
                            let new = Value::Int([10_000, 40_000, 64_008, 64_000][next(4)]);
                            let command = Command::SetValue {
                                target: target.clone(),
                                path,
                                old,
                                new,
                            };
                            command.validate(&project).unwrap();
                            command.apply(&mut project, &mut refs).unwrap();
                        }
                    }
                    target
                }
                5 => {
                    // Insert or remove a standalone attached-table record.
                    let table = "drops";
                    let standalone_key = key(&format!("stray_{}", next(3)));
                    let target = RecordRef::new(table, standalone_key.clone());
                    if project
                        .tables
                        .get(table)
                        .is_some_and(|records| records.contains_key(&standalone_key))
                    {
                        let old = project
                            .tables
                            .get(table)
                            .and_then(|records| records.get(&standalone_key))
                            .cloned();
                        project.remove_record(table, &standalone_key);
                        refs.update_record(table, &standalone_key, old.as_ref(), None);
                    } else {
                        let mut record = record_blank(&project, table);
                        let owner = if next(2) == 0 {
                            key("npc_0")
                        } else {
                            key("missing_npc")
                        };
                        record.insert("npc_id".to_owned(), Value::Ref(RefValue::Key(owner)));
                        project.insert_record(table, standalone_key.clone(), record.clone());
                        refs.update_record(table, &standalone_key, None, Some(&record));
                    }
                    target
                }
                6 => {
                    // Edit a map: bounds, spawns, chests or warps.
                    let map_key = map_keys[next(map_keys.len())].clone();
                    let target = RecordRef::new("maps", map_key.clone());
                    let old = project.map_documents.get(&map_key).cloned();
                    if let Some(mut map) = old.clone() {
                        let schema = map_schema();
                        match next(4) {
                            0 => {
                                set_map_size(
                                    &mut map,
                                    &schema,
                                    2 + next(10) as i32,
                                    2 + next(10) as i32,
                                );
                            }
                            1 => {
                                let spawns = map.entity_layers.entry("spawns".into()).or_default();
                                if spawns.len() > 1 {
                                    spawns.remove(next(spawns.len()));
                                } else {
                                    push_spawn(
                                        &mut map,
                                        next(20) as i32 - 2,
                                        next(20) as i32 - 2,
                                        match next(3) {
                                            0 => RefValue::Key(
                                                npc_keys[next(npc_keys.len())].clone(),
                                            ),
                                            1 => RefValue::Dangling(5),
                                            _ => RefValue::None,
                                        },
                                    );
                                }
                            }
                            2 => {
                                let items = map.entity_layers.entry("chests".into()).or_default();
                                if items.is_empty() {
                                    push_item(
                                        &mut map,
                                        next(15) as i32,
                                        next(15) as i32,
                                        RefValue::Key(key("ghost_item")),
                                    );
                                } else {
                                    items.clear();
                                }
                            }
                            _ => {
                                let warps = map.entity_layers.entry("warps".into()).or_default();
                                if warps.is_empty() {
                                    push_warp(
                                        &mut map,
                                        next(15) as i32 - 2,
                                        next(15) as i32 - 2,
                                        RefValue::Key(map_keys[next(map_keys.len())].clone()),
                                        next(15) as i32 - 2,
                                        next(15) as i32,
                                        0,
                                    );
                                } else {
                                    let warp_index = next(warps.len());
                                    let warp = &mut warps[warp_index];
                                    if let Some(Value::Struct(to)) = warp.get_mut("to") {
                                        to.insert(
                                            "map".into(),
                                            Value::Ref(match next(3) {
                                                0 => RefValue::Key(
                                                    map_keys[next(map_keys.len())].clone(),
                                                ),
                                                1 => RefValue::Dangling(3),
                                                _ => RefValue::None,
                                            }),
                                        );
                                    }
                                }
                            }
                        }
                        project.insert_map_document(map_key.clone(), map.clone());
                        refs.update_map(&map_key, old.as_ref(), Some(&map));
                    }
                    target
                }
                _ => {
                    // Toggle a map's existence; warps pointing at it become missing.
                    let map_key = map_keys[next(map_keys.len())].clone();
                    let target = RecordRef::new("maps", map_key.clone());
                    let old = project.map_documents.get(&map_key).cloned();
                    if let Some(old) = old {
                        project.remove_map_document(&map_key);
                        refs.update_map(&map_key, Some(&old), None);
                    } else {
                        let map = empty_map(10, 10);
                        project.insert_map_document(map_key.clone(), map.clone());
                        refs.update_map(&map_key, None, Some(&map));
                    }
                    target
                }
            };

            let update = validate_incremental(&project, &refs, std::slice::from_ref(&changed));
            apply_incremental(&mut incremental, &update);
            let full = validate(&project, &refs);
            assert_eq!(
                incremental, full,
                "incremental mismatch after step {step} on {changed}"
            );
            assert_eq!(
                refs,
                RefIndex::build(&project),
                "ref index after step {step}"
            );
            assert_eq!(
                update.problems,
                validate_records(&project, &refs, std::slice::from_ref(&changed))
            );
        }
    }

    #[test]
    fn level_fields_above_the_cap_are_errors() {
        let mut fixture = project();
        let item_schema = fixture.schema("items").unwrap().clone();
        let mut item = blank_record(&item_schema);
        item.insert("name".to_owned(), Value::Str("Too High".to_owned()));
        item.insert("level_requirement".to_owned(), Value::Int(254));
        fixture.insert_record("items", key("too_high"), item);

        let npc_schema = fixture.schema("npcs").unwrap().clone();
        let mut npc = blank_record(&npc_schema);
        npc.insert("name".to_owned(), Value::Str("Huge".to_owned()));
        npc.insert("level".to_owned(), Value::Int(300));
        fixture.insert_record("npcs", key("huge"), npc);

        let spell_schema = fixture.schema("spells").unwrap().clone();
        let mut spell = blank_record(&spell_schema);
        spell.insert("name".to_owned(), Value::Str("Overcap".to_owned()));
        spell.insert("max_skill_level".to_owned(), Value::Int(254));
        fixture.insert_record("spells", key("overcap"), spell);

        let inn_schema = fixture.schema("inns").unwrap().clone();
        let mut inn = blank_record(&inn_schema);
        inn.insert("name".to_owned(), Value::Str("Inn".to_owned()));
        inn.insert("alternate_spawn_level".to_owned(), Value::Int(254));
        fixture.insert_record("inns", key("inn"), inn);

        let master_schema = fixture.schema("skill_masters").unwrap().clone();
        let mut master = blank_record(&master_schema);
        master.insert("name".to_owned(), Value::Str("Trainer".to_owned()));
        let mut skill = Record::new();
        skill.insert("level_requirement".to_owned(), Value::Int(254));
        master.insert("skills".to_owned(), Value::List(vec![Value::Struct(skill)]));
        fixture.insert_record("skill_masters", key("trainer"), master);

        let shop_schema = fixture.schema("shops").unwrap().clone();
        let mut shop = blank_record(&shop_schema);
        shop.insert("name".to_owned(), Value::Str("Char Cap".to_owned()));
        shop.insert("max_level".to_owned(), Value::Int(253));
        fixture.insert_record("shops", key("char_cap"), shop);

        let mut map = empty_map(10, 10);
        push_warp(&mut map, 2, 1, RefValue::None, 0, 0, 254);
        fixture.insert_map_document(key("test_map"), map);

        let found = problems(&fixture);
        let cap_errors: Vec<_> = found
            .iter()
            .filter(|problem| problem.code == LEVEL_ABOVE_CAP)
            .collect();
        assert_eq!(cap_errors.len(), 5, "{found:#?}");
        for problem in &cap_errors {
            assert_eq!(problem.severity, Severity::Error);
            assert!(problem.message.contains("level cap"), "{}", problem.message);
        }
        let range_warnings: Vec<_> = found
            .iter()
            .filter(|problem| problem.code == VALUE_OUT_OF_RANGE)
            .collect();
        assert_eq!(range_warnings.len(), 2, "{found:#?}");
        for problem in &range_warnings {
            assert_eq!(problem.severity, Severity::Warning);
            assert!(problem.message.contains("253"), "{}", problem.message);
            assert!(problem.message.contains("254"), "{}", problem.message);
        }
        let message_for = |key_name: &str| {
            cap_errors
                .iter()
                .find(|problem| {
                    matches!(
                        &problem.location,
                        Location::Record { key: record_key, .. } if record_key == &key(key_name)
                    )
                })
                .map(|problem| problem.message.as_str())
                .expect("cap error")
        };
        // Char-encoded fields are limited to 252 even though max_level is 253.
        for key_name in ["huge", "inn", "trainer", "char_cap"] {
            let message = message_for(key_name);
            assert!(message.contains("252"), "{key_name}: {message}");
            assert!(message.contains("253"), "{key_name}: {message}");
        }
        let map_error = cap_errors
            .iter()
            .find(|problem| {
                matches!(
                    &problem.location,
                    Location::Map { key: map_key, path, .. }
                        if map_key == &key("test_map")
                            && path.as_str() == "warps[2,1].level_required"
                )
            })
            .expect("map warp cap error");
        assert!(map_error.message.contains("252"), "{}", map_error.message);
        assert!(map_error.message.contains("253"), "{}", map_error.message);
        assert!(cap_errors.iter().any(|problem| matches!(
            &problem.location,
            Location::Record { table, key: record_key, path }
                if table == "skill_masters"
                    && record_key == &key("trainer")
                    && path.as_str() == "skills[0].level_requirement"
        )));

        // Values at each field's cap are accepted.
        let mut ok = project();
        let schema = ok.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Capped".to_owned()));
        item.insert("level_requirement".to_owned(), Value::Int(253));
        ok.insert_record("items", key("capped"), item);
        let npc_schema = ok.schema("npcs").unwrap().clone();
        let mut npc = blank_record(&npc_schema);
        npc.insert("name".to_owned(), Value::Str("Char Capped".to_owned()));
        npc.insert("level".to_owned(), Value::Int(252));
        ok.insert_record("npcs", key("char_capped"), npc);
        assert!(
            !problems(&ok)
                .iter()
                .any(|problem| problem.code == LEVEL_ABOVE_CAP)
        );

        // The cap follows formulas.toml max_level when it is lower.
        let mut lowered = project();
        lowered.formulas.max_level = 100;
        let schema = lowered.schema("items").unwrap().clone();
        let mut item = blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Above Lowered".to_owned()));
        item.insert("level_requirement".to_owned(), Value::Int(101));
        lowered.insert_record("items", key("above_lowered"), item);
        let npc_schema = lowered.schema("npcs").unwrap().clone();
        let mut npc = blank_record(&npc_schema);
        npc.insert("name".to_owned(), Value::Str("Npc Lowered".to_owned()));
        npc.insert("level".to_owned(), Value::Int(101));
        lowered.insert_record("npcs", key("npc_lowered"), npc);
        let found = problems(&lowered);
        let lowered_errors: Vec<_> = found
            .iter()
            .filter(|problem| problem.code == LEVEL_ABOVE_CAP)
            .collect();
        assert_eq!(lowered_errors.len(), 2, "{found:#?}");
        for problem in lowered_errors {
            assert!(problem.message.contains("100"), "{}", problem.message);
            assert!(!problem.message.contains("252"), "{}", problem.message);
        }
    }

    #[test]
    fn coordinate_triple_outside_map_bounds_is_a_warning() {
        let mut project = project();
        project.insert_map_document(key("test_map"), empty_map(10, 10));

        let inn_schema = project.schema("inns").unwrap().clone();
        let mut out_of_bounds = blank_record(&inn_schema);
        out_of_bounds.insert("name".to_owned(), Value::Str("Far Inn".to_owned()));
        out_of_bounds.insert(
            "spawn_map".to_owned(),
            Value::Ref(RefValue::Key(key("test_map"))),
        );
        out_of_bounds.insert("spawn_x".to_owned(), Value::Int(11));
        out_of_bounds.insert("spawn_y".to_owned(), Value::Int(2));
        project.insert_record("inns", key("far_inn"), out_of_bounds);

        // The inclusive stored bounds width/height are valid.
        let mut in_bounds = blank_record(&inn_schema);
        in_bounds.insert("name".to_owned(), Value::Str("Edge Inn".to_owned()));
        in_bounds.insert(
            "spawn_map".to_owned(),
            Value::Ref(RefValue::Key(key("test_map"))),
        );
        in_bounds.insert("spawn_x".to_owned(), Value::Int(10));
        in_bounds.insert("spawn_y".to_owned(), Value::Int(10));
        project.insert_record("inns", key("edge_inn"), in_bounds);

        // Coordinate roles set by a Teleport case resolve the same way.
        let item_schema = project.schema("items").unwrap().clone();
        let mut scroll = blank_record(&item_schema);
        scroll.insert("name".to_owned(), Value::Str("Far Scroll".to_owned()));
        scroll.insert("type".to_owned(), Value::Enum("Teleport".to_owned()));
        scroll.insert(
            "spec1".to_owned(),
            Value::Ref(RefValue::Key(key("test_map"))),
        );
        scroll.insert("spec2".to_owned(), Value::Int(4));
        scroll.insert("spec3".to_owned(), Value::Int(12));
        project.insert_record("items", key("far_scroll"), scroll);

        let found = problems(&project);
        let warnings: Vec<&Problem> = found
            .iter()
            .filter(|problem| problem.code == COORD_OFF_MAP)
            .collect();
        assert_eq!(warnings.len(), 2, "{found:#?}");
        assert!(
            warnings
                .iter()
                .all(|problem| problem.severity == Severity::Warning)
        );
        let inn_warning = warnings
            .iter()
            .find(|problem| {
                matches!(
                    &problem.location,
                    Location::Record { table, key: record_key, .. }
                        if table == "inns" && record_key == &key("far_inn")
                )
            })
            .expect("inn coordinate warning");
        assert_eq!(
            inn_warning.location,
            Location::Record {
                table: "inns".into(),
                key: key("far_inn"),
                path: FieldPath::new("spawn_map"),
            }
        );
        assert!(
            inn_warning.message.contains("(11,2)"),
            "{}",
            inn_warning.message
        );
        assert!(
            inn_warning.message.contains("test_map"),
            "{}",
            inn_warning.message
        );
        let item_warning = warnings
            .iter()
            .find(|problem| {
                matches!(
                    &problem.location,
                    Location::Record { table, key: record_key, .. }
                        if table == "items" && record_key == &key("far_scroll")
                )
            })
            .expect("item coordinate warning");
        assert_eq!(
            item_warning.location,
            Location::Record {
                table: "items".into(),
                key: key("far_scroll"),
                path: FieldPath::new("spec1"),
            }
        );
        assert!(
            item_warning.message.contains("(4,12)"),
            "{}",
            item_warning.message
        );
    }

    #[test]
    fn all_codes_are_unique_and_documented() {
        let unique: std::collections::BTreeSet<&str> = CODE_NAMES.iter().copied().collect();
        assert_eq!(unique.len(), CODE_NAMES.len());
    }

    #[test]
    fn string_tables_report_unencodable_text_and_bad_word_entries() {
        let mut project = Project::from_preset("0.3.x", "Strings validation").expect("preset");
        project.insert_client_file(
            "strings/dat001.toml".to_owned(),
            "encoding = \"plain\"\nlines = [\"ok\", \"not \u{4e16}\"]\ntrailing_newline = true\n"
                .as_bytes()
                .to_vec(),
        );
        project.insert_client_file(
            "strings/dat003.toml".to_owned(),
            "encoding = \"whole_file_scramble_26\"\nlines = [\"good::bad:\"]\ntrailing_newline = false\n"
                .as_bytes()
                .to_vec(),
        );
        let refs = RefIndex::build(&project);
        let problems = validate(&project, &refs);
        assert!(
            problems.iter().any(|problem| {
                problem.code == STRING_ENCODING
                    && problem.severity == Severity::Error
                    && problem.location
                        == Location::File {
                            path: "client/strings/dat001.toml:2".to_owned(),
                        }
                    && problem.message.contains('世')
            }),
            "{problems:?}"
        );
        assert!(
            problems.iter().any(|problem| {
                problem.code == WORD_FILTER_DELIMITER
                    && problem.location
                        == Location::File {
                            path: "client/strings/dat003.toml:1".to_owned(),
                        }
            }),
            "{problems:?}"
        );
    }

    #[test]
    fn help_pages_report_unknown_tags_and_broken_links() {
        let mut project = Project::from_preset("0.3.x", "Help validation").expect("preset");
        project.insert_client_file(
            "help/index.txt".to_owned(),
            b"<bold>Index\n<link missing>Missing\n<normal noicom>Odd\n".to_vec(),
        );
        let refs = RefIndex::build(&project);
        let problems = validate(&project, &refs);
        let help: Vec<&Problem> = problems
            .iter()
            .filter(|problem| {
                matches!(&problem.location, Location::File { path } if path.starts_with("client/help/index.txt"))
            })
            .collect();
        assert!(
            help.iter().any(|problem| {
                problem.code == HELP_BROKEN_LINK && problem.message.contains("missing")
            }),
            "{help:?}"
        );
        assert!(
            help.iter().any(|problem| {
                problem.code == HELP_UNKNOWN_TAG && problem.message.contains("noicom")
            }),
            "{help:?}"
        );
        assert_eq!(
            help.iter()
                .filter(|problem| problem.code == HELP_UNKNOWN_TAG)
                .count(),
            1
        );
    }

    #[test]
    fn quest_diagnostics_and_missing_refs_are_file_line_problems() {
        let mut project = Project::from_preset("0.3.x", "Quest Problems").expect("preset");
        let schema = project.schema("items").expect("items schema").clone();
        let sword = key("sword");
        let mut item = crate::project::blank_record(&schema);
        item.insert("name".to_owned(), Value::Str("Sword".into()));
        project.insert_record("items", sword.clone(), item);
        let quest = key("tutorial");
        project.insert_quest(
            quest.clone(),
            crate::project::QuestSource {
                dialect: crate::project::QuestDialect::Original,
                text: "state Begin\n{\n\taction Nope()\n\taction GiveItem( 42 )\n\taction GiveItem( @item:sword )\n\taction GiveItem( @item:ghost )\n\trule Always() goto Nowhere\n}\n".to_owned(),
            },
        );
        let refs = RefIndex::build(&project);
        let problems = validate(&project, &refs);
        let quest_problems: Vec<&Problem> = problems
            .iter()
            .filter(|problem| {
                matches!(
                    &problem.location,
                    Location::File { path } if path.starts_with("quests/tutorial.oqf:")
                )
            })
            .collect();
        let has = |severity: Severity, code: &str, line: u32| {
            quest_problems.iter().any(|problem| {
                problem.severity == severity
                    && problem.code == code
                    && matches!(
                        &problem.location,
                        Location::File { path } if path == &format!("quests/tutorial.oqf:{line}")
                    )
            })
        };
        assert!(
            has(Severity::Error, "unknown-action", 3),
            "{quest_problems:?}"
        );
        assert!(
            has(Severity::Warning, "raw-number", 4),
            "{quest_problems:?}"
        );
        assert!(has(Severity::Error, MISSING_REF, 6), "{quest_problems:?}");
        assert!(
            has(Severity::Error, "unknown-state", 7),
            "{quest_problems:?}"
        );

        // Removing the referenced item reports the symbolic reference as missing,
        // both in a full pass and in incremental validation of the changed item.
        project
            .tables
            .get_mut("items")
            .unwrap()
            .shift_remove(&sword);
        let refs = RefIndex::build(&project);
        let problems = validate(&project, &refs);
        assert!(
            problems.iter().any(|problem| {
                problem.code == MISSING_REF
                    && matches!(
                        &problem.location,
                        Location::File { path } if path == "quests/tutorial.oqf:5"
                    )
            }),
            "{problems:?}"
        );
        let incremental = validate_incremental(
            &project,
            &refs,
            &[RecordRef::new("items".to_owned(), sword)],
        );
        assert!(
            incremental
                .records
                .contains(&RecordRef::new("quests".to_owned(), quest)),
            "the quest is revalidated when a referenced item changes: {:?}",
            incremental.records
        );
        assert!(incremental.problems.iter().any(|problem| {
            problem.code == MISSING_REF
                && matches!(
                    &problem.location,
                    Location::File { path } if path == "quests/tutorial.oqf:5"
                )
        }));
    }

    #[test]
    fn missing_graphics_are_reported_for_records_and_map_layers() {
        use eostudio_egf::bitmap::BitmapFormat;

        let mut project = project();
        let format = BitmapFormat::default_new();
        // Existing libraries with an unrelated entry, so missing references
        // are missing-entry errors rather than an absent-library warning.
        for file in ["gfx023", "gfx021", "gfx024", "gfx003", "gfx004"] {
            project.gfx_insert_png(file, 9999, Vec::new(), format.clone());
        }
        let item_schema = project.schema("items").expect("items schema").clone();
        let mut item = blank_record(&item_schema);
        item.insert("name".to_owned(), Value::Str("Broken Sword".into()));
        item.insert("graphic_id".to_owned(), Value::Int(5));
        project.insert_record("items", key("broken_sword"), item);
        let npc_schema = project.schema("npcs").expect("npcs schema").clone();
        let mut npc = blank_record(&npc_schema);
        npc.insert("name".to_owned(), Value::Str("Ghost Fox".into()));
        npc.insert("graphic_id".to_owned(), Value::Int(2));
        project.insert_record("npcs", key("ghost_fox"), npc);
        let spell_schema = project.schema("spells").expect("spells schema").clone();
        let mut spell = blank_record(&spell_schema);
        spell.insert("name".to_owned(), Value::Str("Missing Spark".into()));
        spell.insert("graphic_id".to_owned(), Value::Int(3));
        project.insert_record("spells", key("missing_spark"), spell);

        let mut map = empty_map(10, 10);
        map.header.insert("fill_tile".to_owned(), Value::Int(2));
        map.graphic_layers
            .get_mut("ground")
            .unwrap()
            .rows
            .push(GraphicRow {
                y: 4,
                tiles: vec![GraphicTile { x: 3, graphic: 7 }],
            });
        map.graphic_layers
            .get_mut("objects")
            .unwrap()
            .rows
            .push(GraphicRow {
                y: 5,
                tiles: vec![GraphicTile { x: 6, graphic: 8 }],
            });
        project.insert_map_document(key("test_map"), map);

        let found = problems(&project);
        let missing: Vec<&Problem> = found
            .iter()
            .filter(|problem| problem.code == MISSING_GRAPHIC)
            .collect();
        let has_record = |table: &str, record: &str, path: &str| {
            missing.iter().any(|problem| {
                problem.location
                    == Location::Record {
                        table: table.to_owned(),
                        key: key(record),
                        path: FieldPath::new(path),
                    }
            })
        };
        assert!(
            has_record("items", "broken_sword", "graphic_id"),
            "{missing:?}"
        );
        assert!(has_record("npcs", "ghost_fox", "graphic_id"), "{missing:?}");
        assert!(
            has_record("spells", "missing_spark", "graphic_id"),
            "{missing:?}"
        );
        assert!(
            missing.iter().any(|problem| {
                problem.message.contains("Ground fill")
                    && matches!(
                        &problem.location,
                        Location::Map { key: map_key, x: None, y: None, path }
                            if map_key == &key("test_map") && path.as_str() == "fill_tile"
                    )
            }),
            "{missing:?}"
        );
        assert!(
            missing.iter().any(|problem| {
                problem.message.contains("Ground tile (3,4)")
                    && matches!(
                        &problem.location,
                        Location::Map { key: map_key, x: Some(3), y: Some(4), .. }
                            if map_key == &key("test_map")
                    )
            }),
            "{missing:?}"
        );
        assert!(
            missing.iter().any(|problem| {
                problem.message.contains("Objects tile (6,5)")
                    && matches!(
                        &problem.location,
                        Location::Map { key: map_key, x: Some(6), y: Some(5), .. }
                            if map_key == &key("test_map")
                    )
            }),
            "{missing:?}"
        );
        assert!(
            missing
                .iter()
                .all(|problem| problem.severity == Severity::Error),
            "missing graphics are errors"
        );

        // Adding the referenced bitmaps clears the related problems.
        for (entry_id, resource) in [("gfx023", 109u32), ("gfx021", 141), ("gfx024", 107)] {
            project.gfx_insert_png(entry_id, resource, Vec::new(), format.clone());
        }
        for resource in [102u32, 107, 108] {
            project.gfx_insert_png("gfx003", resource, Vec::new(), format.clone());
        }
        for resource in [100u32, 108] {
            project.gfx_insert_png("gfx004", resource, Vec::new(), format.clone());
        }
        let after = problems(&project);
        let remaining: Vec<&Problem> = after
            .iter()
            .filter(|problem| problem.code == MISSING_GRAPHIC)
            .collect();
        assert!(remaining.is_empty(), "{remaining:?}");
    }

    #[test]
    fn a_missing_graphics_library_is_one_warning_not_an_error_per_use() {
        use eostudio_egf::bitmap::BitmapFormat;

        let mut project = project();
        let item_schema = project.schema("items").expect("items schema").clone();
        for (name, graphic) in [("first_sword", 5), ("second_sword", 6)] {
            let mut item = blank_record(&item_schema);
            item.insert("name".to_owned(), Value::Str(name.into()));
            item.insert("graphic_id".to_owned(), Value::Int(graphic));
            project.insert_record("items", key(name), item);
        }
        let mut map = empty_map(10, 10);
        map.header.insert("fill_tile".to_owned(), Value::Int(2));
        let ground = map.graphic_layers.get_mut("ground").unwrap();
        ground.rows.push(GraphicRow {
            y: 4,
            tiles: vec![
                GraphicTile { x: 3, graphic: 7 },
                GraphicTile { x: 4, graphic: 8 },
            ],
        });
        map.graphic_layers
            .get_mut("objects")
            .unwrap()
            .rows
            .push(GraphicRow {
                y: 5,
                tiles: vec![GraphicTile { x: 6, graphic: 9 }],
            });
        project.insert_map_document(key("test_map"), map);

        let found = problems(&project);
        assert!(
            !found.iter().any(|problem| problem.code == MISSING_GRAPHIC),
            "no per-use missing-graphic errors while the libraries are absent: {found:?}"
        );
        let warnings: Vec<&Problem> = found
            .iter()
            .filter(|problem| problem.code == MISSING_GRAPHICS_LIBRARY)
            .collect();
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        let library = |file: &str| {
            warnings.iter().find(|problem| {
                problem.location
                    == Location::GfxLibrary {
                        file: file.to_owned(),
                    }
            })
        };
        let tiles = library("gfx003").expect("one Map Tiles warning for fill and tiles");
        assert_eq!(tiles.severity, Severity::Warning);
        assert_eq!(
            tiles.message,
            "The graphics library Map Tiles is not in this project, so its graphics cannot be checked"
        );
        assert!(
            library("gfx004").is_some_and(|problem| problem.message
                == "The graphics library Map Objects is not in this project, so its graphics cannot be checked"),
            "one Map Objects warning for all cells: {warnings:?}"
        );
        assert!(
            library("gfx023").is_some_and(|problem| problem.message
                == "The graphics library Map Items is not in this project, so its graphics cannot be checked"),
            "one Map Items warning for both items: {warnings:?}"
        );

        // A library that exists but lacks one entry still reports an error.
        project.gfx_insert_png("gfx023", 109, Vec::new(), BitmapFormat::default_new());
        let after = problems(&project);
        let errors: Vec<&Problem> = after
            .iter()
            .filter(|problem| problem.code == MISSING_GRAPHIC)
            .collect();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].severity == Severity::Error
                && matches!(
                    &errors[0].location,
                    Location::Record { table, key: record_key, path }
                        if table == "items"
                            && record_key == &key("second_sword")
                            && path.as_str() == "graphic_id"
                ),
            "{errors:?}"
        );
        assert!(
            !after.iter().any(|problem| {
                problem.code == MISSING_GRAPHICS_LIBRARY
                    && problem.location
                        == Location::GfxLibrary {
                            file: "gfx023".to_owned(),
                        }
            }),
            "the warning disappears once Map Items exists"
        );
    }

    #[test]
    fn quest_npc_behavior_reference_without_a_behavior_id_is_a_plain_problem() {
        let mut project = project();
        let npcs_schema = project.schema("npcs").expect("npcs schema").clone();
        let mut npc = crate::project::blank_record(&npcs_schema);
        npc.insert("name".to_owned(), Value::Str("Villager".into()));
        project.insert_record("npcs", key("villager"), npc);
        let quest = key("tutorial");
        project.insert_quest(
            quest,
            crate::project::QuestSource {
                dialect: crate::project::QuestDialect::Original,
                text: "state Begin\n{\n\taction AddNpcChat( @npc:villager, \"hi\" )\n}\n"
                    .to_owned(),
            },
        );
        let problems = problems(&project);
        let problem = problems
            .iter()
            .find(|problem| problem.code == "missing-npc-behavior")
            .unwrap_or_else(|| panic!("expected behavior problem: {problems:?}"));
        assert_eq!(problem.severity, Severity::Error);
        assert_eq!(
            problem.message,
            "Villager has no quest behavior id, so it can't be used in AddNpcChat"
        );
    }
}
