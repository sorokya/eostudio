//! Built-in schema presets (M1.2).
//!
//! The TOML files live in `crates/eostudio-core/presets/<preset>/<table>.toml`
//! and are embedded with `include_str!`, so the core stays wasm-clean and
//! needs no filesystem access.

use super::Schema;

/// Preset names in preference order; `"0.3.x"` is the default.
pub const PRESET_NAMES: &[&str] = &["0.3.x", "0.0.28"];
/// The default preset name (DESIGN.md D23).
pub const DEFAULT_PRESET: &str = "0.3.x";

/// Table names embedded in a preset, in canonical order.
pub const TABLE_NAMES: &[&str] = &[
    "items",
    "npcs",
    "spells",
    "classes",
    "shops",
    "skill_masters",
    "drops",
    "inns",
    "talk",
    "maps",
];

/// Tables that references may name even though they have fixed layouts in code
/// rather than a schema file (`maps`) or are modelled outside the schema
/// presets (`quests`).
const EXTRA_REF_TABLES: &[&str] = &["maps", "quests"];

/// Returns the built-in preset names, default first.
pub fn preset_names() -> &'static [&'static str] {
    PRESET_NAMES
}

/// The embedded schema source files of a built-in preset, in canonical table
/// order, as `(table, source)` pairs.
///
/// Used when creating a project (copying the preset into `schema/`).
pub fn preset_sources(preset: &str) -> Vec<(&'static str, &'static str)> {
    match preset {
        "0.3.x" => vec![
            ("items", include_str!("../../presets/0.3.x/items.toml")),
            ("npcs", include_str!("../../presets/0.3.x/npcs.toml")),
            ("spells", include_str!("../../presets/0.3.x/spells.toml")),
            ("classes", include_str!("../../presets/0.3.x/classes.toml")),
            ("shops", include_str!("../../presets/0.3.x/shops.toml")),
            (
                "skill_masters",
                include_str!("../../presets/0.3.x/skill_masters.toml"),
            ),
            ("drops", include_str!("../../presets/0.3.x/drops.toml")),
            ("inns", include_str!("../../presets/0.3.x/inns.toml")),
            ("talk", include_str!("../../presets/0.3.x/talk.toml")),
            ("maps", include_str!("../../presets/0.3.x/maps.toml")),
        ],
        "0.0.28" => vec![
            ("items", include_str!("../../presets/0.0.28/items.toml")),
            ("npcs", include_str!("../../presets/0.0.28/npcs.toml")),
            ("spells", include_str!("../../presets/0.0.28/spells.toml")),
            ("classes", include_str!("../../presets/0.0.28/classes.toml")),
            ("shops", include_str!("../../presets/0.0.28/shops.toml")),
            (
                "skill_masters",
                include_str!("../../presets/0.0.28/skill_masters.toml"),
            ),
            ("drops", include_str!("../../presets/0.0.28/drops.toml")),
            ("inns", include_str!("../../presets/0.0.28/inns.toml")),
            ("talk", include_str!("../../presets/0.0.28/talk.toml")),
            ("maps", include_str!("../../presets/0.0.28/maps.toml")),
        ],
        other => panic!("unknown schema preset `{other}`"),
    }
}

/// The built-in map schema source for a preset as `(table, source)`.
pub fn preset_map_source(preset: &str) -> Option<(&'static str, &'static str)> {
    current_source(preset, "maps").map(|source| ("maps", source))
}

/// Upgrades a per-project schema file that is still byte-for-byte a built-in
/// preset from before the M5 per-case bounds changes, the M4.9 (enum flags,
/// tooltips and coordinate roles), M4.8 (type-aware presentation and help) or
/// earlier M4.7/M4.6 changes. A file
/// the user has edited does not match and is left untouched, except that a
/// modified `skill_masters` copy still using the pre-M4.7 INT/WIS layout order
/// gets that order fixed.
pub fn upgrade_unmodified_schema(preset: &str, table: &str, source: &str) -> Option<String> {
    let current = current_source(preset, table)?;
    if source == current {
        return None;
    }
    let legacy = legacy_sources(preset, table)?;
    if legacy.contains(&source) {
        return Some(current.to_owned());
    }
    // M4.7 Q1: a modified skill-master copy whose vanilla layout still has the
    // old INT/WIS order is rewritten through TOML as a fallback.
    if table == "skill_masters" {
        return rewrite_skill_master_vanilla_layout(source);
    }
    // fb4-shell: the previous preset put Trades and Crafts on separate tabs;
    // without those two tab hints the file is the current single-panel preset.
    if table == "shops" {
        let normalized = source
            .replace(
                "label = \"Trades\"\ngroup = \"Trades\"\ntab = \"Trades\"",
                "label = \"Trades\"\ngroup = \"Trades\"\ntab = \"General\"",
            )
            .replace(
                "label = \"Crafts\"\ngroup = \"Crafts\"\ntab = \"Crafts\"",
                "label = \"Crafts\"\ngroup = \"Crafts\"\ntab = \"General\"",
            );
        if normalized != source && normalized == current {
            return Some(current.to_owned());
        }
    }
    None
}

/// Whether `source` is byte-for-byte one of the built-in preset copies
/// (current or any legacy snapshot) for this preset and table.
pub(crate) fn is_unmodified_source(preset: &str, table: &str, source: &str) -> bool {
    current_source(preset, table) == Some(source)
        || legacy_sources(preset, table).is_some_and(|sources| sources.contains(&source))
}

/// Older built-in preset sources for `table`, newest first, used as a
/// compatibility fallback when a newer attached schema cannot validate
/// against a customised owner schema.
pub(crate) fn older_sources(preset: &str, table: &str) -> Vec<&'static str> {
    legacy_sources(preset, table).unwrap_or_default()
}

fn current_source(preset: &str, table: &str) -> Option<&'static str> {
    macro_rules! table_source {
        ($version:literal) => {
            match table {
                "items" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/items.toml"
                ))),
                "npcs" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/npcs.toml"
                ))),
                "spells" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/spells.toml"
                ))),
                "classes" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/classes.toml"
                ))),
                "shops" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/shops.toml"
                ))),
                "skill_masters" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/skill_masters.toml"
                ))),
                "drops" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/drops.toml"
                ))),
                "inns" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/inns.toml"
                ))),
                "talk" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/talk.toml"
                ))),
                "maps" => Some(include_str!(concat!(
                    "../../presets/",
                    $version,
                    "/maps.toml"
                ))),
                _ => None,
            }
        };
    }
    match preset {
        "0.3.x" => table_source!("0.3.x"),
        "0.0.28" => table_source!("0.0.28"),
        _ => None,
    }
}

fn legacy_sources(preset: &str, table: &str) -> Option<Vec<&'static str>> {
    macro_rules! legacy_table {
        ($version:literal) => {{
            let m5 = match table {
                "items" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m5/items.toml"))
                }
                "npcs" => include_str!(concat!("../../presets/legacy/", $version, "/m5/npcs.toml")),
                "spells" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m5/spells.toml"
                )),
                "classes" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m5/classes.toml"
                )),
                "shops" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m5/shops.toml"))
                }
                "skill_masters" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m5/skill_masters.toml"
                )),
                "drops" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m5/drops.toml"))
                }
                "inns" => include_str!(concat!("../../presets/legacy/", $version, "/m5/inns.toml")),
                "talk" => include_str!(concat!("../../presets/legacy/", $version, "/m5/talk.toml")),
                _ => return None,
            };
            let m49j = match table {
                "items" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/items.toml"
                )),
                "npcs" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/npcs.toml"
                )),
                "spells" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/spells.toml"
                )),
                "classes" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/classes.toml"
                )),
                "shops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/shops.toml"
                )),
                "skill_masters" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/skill_masters.toml"
                )),
                "drops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/drops.toml"
                )),
                "inns" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/inns.toml"
                )),
                "talk" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49j/talk.toml"
                )),
                _ => return None,
            };
            let m49e = match table {
                "items" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/items.toml"
                )),
                "npcs" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/npcs.toml"
                )),
                "spells" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/spells.toml"
                )),
                "classes" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/classes.toml"
                )),
                "shops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/shops.toml"
                )),
                "skill_masters" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/skill_masters.toml"
                )),
                "drops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/drops.toml"
                )),
                "inns" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/inns.toml"
                )),
                "talk" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m49e/talk.toml"
                )),
                _ => return None,
            };
            let m48 = match table {
                "items" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m48/items.toml"
                )),
                "npcs" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m48/npcs.toml"))
                }
                "spells" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m48/spells.toml"
                )),
                "classes" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m48/classes.toml"
                )),
                "shops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m48/shops.toml"
                )),
                "skill_masters" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m48/skill_masters.toml"
                )),
                "drops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m48/drops.toml"
                )),
                "inns" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m48/inns.toml"))
                }
                "talk" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m48/talk.toml"))
                }
                _ => return None,
            };
            let m47 = match table {
                "items" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m47/items.toml"
                )),
                "npcs" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m47/npcs.toml"))
                }
                "spells" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m47/spells.toml"
                )),
                "classes" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m47/classes.toml"
                )),
                "shops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m47/shops.toml"
                )),
                "skill_masters" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m47/skill_masters.toml"
                )),
                "drops" => include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m47/drops.toml"
                )),
                "inns" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m47/inns.toml"))
                }
                "talk" => {
                    include_str!(concat!("../../presets/legacy/", $version, "/m47/talk.toml"))
                }
                _ => return None,
            };
            let mut legacy = vec![m5, m49j, m49e, m48, m47];
            match table {
                "items" => legacy.push(include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m46/items.toml"
                ))),
                "npcs" => {
                    legacy.push(include_str!(concat!(
                        "../../presets/legacy/",
                        $version,
                        "/npcs.toml"
                    )));
                    legacy.push(include_str!(concat!(
                        "../../presets/legacy/",
                        $version,
                        "/m46/npcs.toml"
                    )));
                }
                "spells" => legacy.push(include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m46/spells.toml"
                ))),
                "classes" => legacy.push(include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m46/classes.toml"
                ))),
                "inns" => legacy.push(include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m46/inns.toml"
                ))),
                "skill_masters" => legacy.push(include_str!(concat!(
                    "../../presets/legacy/",
                    $version,
                    "/m46/skill_masters.toml"
                ))),
                _ => {}
            }
            Some(legacy)
        }};
    }
    match preset {
        "0.3.x" => legacy_table!("0.3.x"),
        "0.0.28" => legacy_table!("0.0.28"),
        _ => None,
    }
}

/// Rewrites the vanilla skill-master layout of a modified schema copy when
/// its INT/WIS requirement fields still use the old order.
fn rewrite_skill_master_vanilla_layout(source: &str) -> Option<String> {
    let mut value: toml::Value = toml::from_str(source).ok()?;
    let items = value
        .get_mut("layouts")?
        .get_mut("vanilla")?
        .get_mut("items")?
        .as_array_mut()?;
    let mut swapped = false;
    swap_requirement_fields(items, &mut swapped);
    if !swapped {
        return None;
    }
    toml::to_string(&value).ok().map(|mut text| {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text
    })
}

fn swap_requirement_fields(items: &mut [toml::Value], swapped: &mut bool) {
    let mut int_index = None;
    let mut wis_index = None;
    for (index, item) in items.iter().enumerate() {
        let Some(field) = item.get("field").and_then(toml::Value::as_str) else {
            continue;
        };
        match field {
            "int_requirement" => int_index = Some(index),
            "wis_requirement" => wis_index = Some(index),
            _ => {}
        }
    }
    if let (Some(int_index), Some(wis_index)) = (int_index, wis_index)
        && int_index < wis_index
    {
        let int_value = toml::Value::String("int_requirement".to_owned());
        let wis_value = toml::Value::String("wis_requirement".to_owned());
        if let Some(table) = items[int_index].as_table_mut() {
            table.insert("field".to_owned(), wis_value.clone());
        }
        if let Some(table) = items[wis_index].as_table_mut() {
            table.insert("field".to_owned(), int_value);
        }
        *swapped = true;
    }
    for item in items.iter_mut() {
        if let Some(nested) = item.get_mut("items").and_then(toml::Value::as_array_mut) {
            swap_requirement_fields(nested, swapped);
        }
    }
}

/// Loads every schema of a built-in preset in canonical table order.
///
/// The embedded files are checked by the crate's tests. An unknown preset name
/// or an invalid embedded schema panics with the schema error, since the
/// preset files are compile-time constants.
pub fn load(preset: &str) -> Vec<Schema> {
    let sources = preset_sources(preset);
    load_sources(preset, &sources)
}

/// Loads all presets as `(preset, schemas)` pairs, in [`preset_names`] order.
pub fn load_all() -> Vec<(&'static str, Vec<Schema>)> {
    PRESET_NAMES
        .iter()
        .map(|preset| (*preset, load(preset)))
        .collect()
}

/// Loads one table schema from a preset, if the preset and table exist.
pub fn load_table(preset: &str, table: &str) -> Option<Schema> {
    load(preset)
        .into_iter()
        .find(|schema| schema.table == table)
}

fn load_sources(preset: &str, sources: &[(&str, &str)]) -> Vec<Schema> {
    let mut known: Vec<&str> = TABLE_NAMES.to_vec();
    known.extend_from_slice(EXTRA_REF_TABLES);
    let mut schemas: Vec<Schema> = Vec::new();
    for (table, source) in sources {
        let file = format!("presets/{preset}/{table}.toml");
        let attach_to = toml::from_str::<toml::Value>(source)
            .ok()
            .and_then(|value| {
                value
                    .get("attach_to")
                    .and_then(toml::Value::as_str)
                    .map(str::to_owned)
            });
        let owner = attach_to
            .and_then(|owner_table| schemas.iter().find(|schema| schema.table == owner_table));
        let parsed = match owner {
            Some(owner) => Schema::parse_with_owner(&file, source, &known, owner),
            None => Schema::parse(&file, source, &known),
        };
        match parsed {
            Ok(schema) => schemas.push(schema),
            Err(errors) => panic!("invalid built-in schema {file}:\n{errors}"),
        }
    }
    schemas
}
