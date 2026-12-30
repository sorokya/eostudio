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
    "arenas",
];

/// Tables that references may name even though they have fixed layouts in code
/// rather than a schema file (`maps`) or are modelled outside the schema
/// presets (`quests`).
const EXTRA_REF_TABLES: &[&str] = &["maps", "quests"];

/// The embedded client string table schema (`schema/strings.toml`) of a
/// built-in preset. Both presets share the 0.0.28/0.3.29K EDF file numbering.
pub fn string_schema_source(preset: &str) -> &'static str {
    match preset {
        "0.3.x" => include_str!("../../presets/0.3.x/strings.toml"),
        "0.0.28" => include_str!("../../presets/0.0.28/strings.toml"),
        other => panic!("unknown schema preset `{other}`"),
    }
}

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
            ("arenas", include_str!("../../presets/0.3.x/arenas.toml")),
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
            ("arenas", include_str!("../../presets/0.0.28/arenas.toml")),
        ],
        other => panic!("unknown schema preset `{other}`"),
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
