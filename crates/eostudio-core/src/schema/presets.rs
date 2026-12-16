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
        ],
        other => panic!("unknown schema preset `{other}`"),
    }
}

/// Upgrades a per-project schema file that is still byte-for-byte a built-in
/// preset from before the M4.7 U1 layout changes (or, for `npcs.toml`, the
/// earlier pre-M4.6 copy). A file the user has edited does not match and is
/// left untouched, except that a modified `skill_masters` copy still using
/// the pre-M4.7 INT/WIS layout order gets that order fixed.
pub fn upgrade_unmodified_schema(preset: &str, table: &str, source: &str) -> Option<String> {
    let current = match (preset, table) {
        ("0.3.x", "items") => include_str!("../../presets/0.3.x/items.toml"),
        ("0.3.x", "npcs") => include_str!("../../presets/0.3.x/npcs.toml"),
        ("0.3.x", "spells") => include_str!("../../presets/0.3.x/spells.toml"),
        ("0.3.x", "classes") => include_str!("../../presets/0.3.x/classes.toml"),
        ("0.3.x", "inns") => include_str!("../../presets/0.3.x/inns.toml"),
        ("0.3.x", "skill_masters") => include_str!("../../presets/0.3.x/skill_masters.toml"),
        ("0.0.28", "items") => include_str!("../../presets/0.0.28/items.toml"),
        ("0.0.28", "npcs") => include_str!("../../presets/0.0.28/npcs.toml"),
        ("0.0.28", "spells") => include_str!("../../presets/0.0.28/spells.toml"),
        ("0.0.28", "classes") => include_str!("../../presets/0.0.28/classes.toml"),
        ("0.0.28", "inns") => include_str!("../../presets/0.0.28/inns.toml"),
        ("0.0.28", "skill_masters") => {
            include_str!("../../presets/0.0.28/skill_masters.toml")
        }
        _ => return None,
    };
    let legacy: Vec<&str> = match (preset, table) {
        ("0.3.x", "items") => vec![include_str!("../../presets/legacy/0.3.x/m46/items.toml")],
        ("0.3.x", "npcs") => vec![
            include_str!("../../presets/legacy/0.3.x/npcs.toml"),
            include_str!("../../presets/legacy/0.3.x/m46/npcs.toml"),
        ],
        ("0.3.x", "spells") => vec![include_str!("../../presets/legacy/0.3.x/m46/spells.toml")],
        ("0.3.x", "classes") => {
            vec![include_str!("../../presets/legacy/0.3.x/m46/classes.toml")]
        }
        ("0.3.x", "inns") => vec![include_str!("../../presets/legacy/0.3.x/m46/inns.toml")],
        ("0.3.x", "skill_masters") => vec![include_str!(
            "../../presets/legacy/0.3.x/m46/skill_masters.toml"
        )],
        ("0.0.28", "items") => {
            vec![include_str!("../../presets/legacy/0.0.28/m46/items.toml")]
        }
        ("0.0.28", "npcs") => vec![
            include_str!("../../presets/legacy/0.0.28/npcs.toml"),
            include_str!("../../presets/legacy/0.0.28/m46/npcs.toml"),
        ],
        ("0.0.28", "spells") => vec![include_str!("../../presets/legacy/0.0.28/m46/spells.toml")],
        ("0.0.28", "classes") => vec![include_str!("../../presets/legacy/0.0.28/m46/classes.toml")],
        ("0.0.28", "inns") => vec![include_str!("../../presets/legacy/0.0.28/m46/inns.toml")],
        ("0.0.28", "skill_masters") => vec![include_str!(
            "../../presets/legacy/0.0.28/m46/skill_masters.toml"
        )],
        _ => return None,
    };
    if legacy.contains(&source) {
        return Some(current.to_owned());
    }
    // M4.7 Q1: a modified skill-master copy whose vanilla layout still has the
    // old INT/WIS order is rewritten through TOML as a fallback.
    if table == "skill_masters" {
        return rewrite_skill_master_vanilla_layout(source);
    }
    None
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
    sources
        .iter()
        .map(|(table, source)| {
            let file = format!("presets/{preset}/{table}.toml");
            match Schema::parse(&file, source, &known) {
                Ok(schema) => schema,
                Err(errors) => panic!("invalid built-in schema {file}:\n{errors}"),
            }
        })
        .collect()
}
