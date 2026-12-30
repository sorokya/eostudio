//! 16×16 generic icons for project tables, trees, Find and the Git panel.
//!
//! The art lives in the shared [`crate::icons`] set so table, toolbar, menu
//! and panel icons share one palette and one classic Windows style.

use bevel::Image;
use eostudio_core::project::Project;
use eostudio_core::schema::ICON_NAMES;

use crate::icons::{self, Icon};

/// Size of every generic table icon, in pixels.
pub const TABLE_ICON_SIZE: u32 = 16;

/// The shared icon for a project table or standalone section.
///
/// Unknown tables get the generic document icon.
pub fn table_icon_kind(table: &str) -> Icon {
    match table {
        "items" => Icon::Items,
        "npcs" => Icon::Npcs,
        "spells" => Icon::Spells,
        "classes" => Icon::Classes,
        "shops" => Icon::Shops,
        "inns" => Icon::Inns,
        "skill_masters" => Icon::SkillMasters,
        "drops" => Icon::Drops,
        "talk" => Icon::Talk,
        "maps" => Icon::Maps,
        "arenas" => Icon::Arena,
        "quests" => Icon::Quests,
        "graphics" | "gfx" => Icon::Graphics,
        "strings" | "client_strings" => Icon::Strings,
        "help" | "help_pages" => Icon::HelpPages,
        "schemas" | "schema" => Icon::Schemas,
        "formulas" | "formula" => Icon::Formulas,
        "interface" => Icon::Interface,
        _ => Icon::Default,
    }
}

/// Returns the app icon named in a schema's `icon` key.
pub fn icon_for_name(name: &str) -> Option<Icon> {
    let canonical = match name {
        "gfx" => "graphics",
        "client_strings" => "strings",
        "schema" => "schemas",
        "formula" => "formulas",
        other => other,
    };
    ICON_NAMES
        .iter()
        .position(|candidate| *candidate == canonical)
        .and_then(|index| Icon::ALL.get(index).copied())
}

/// The generic icon for a table, using the project schema's `icon` when set.
pub fn table_icon_kind_in(project: Option<&Project>, table: &str) -> Icon {
    project
        .and_then(|project| project.schema(table))
        .and_then(|schema| schema.icon.as_deref())
        .and_then(icon_for_name)
        .unwrap_or_else(|| table_icon_kind(table))
}

/// Returns the 16×16 generic icon for `table`.
pub fn table_icon(table: &str) -> Image {
    icons::image(table_icon_kind(table))
}

/// Returns the 16×16 icon for `table` in the open project.
pub fn table_icon_in(project: Option<&Project>, table: &str) -> Image {
    icons::image(table_icon_kind_in(project, table))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLES: &[&str] = &[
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
        "quests",
        "graphics",
        "strings",
        "help",
        "schemas",
        "formulas",
        "interface",
    ];

    #[test]
    fn table_icons_are_distinct_16x16_originals() {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for table in TABLES {
            let icon = table_icon(table);
            assert_eq!((icon.width(), icon.height()), (16, 16), "{table}");
            assert!(
                icon.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 0),
                "{table} icon is fully transparent"
            );
            let rgba = icon.rgba().to_vec();
            assert!(!seen.contains(&rgba), "{table} duplicates another icon");
            seen.push(rgba);
        }
        let fallback = table_icon("unknown_table");
        assert_eq!((fallback.width(), fallback.height()), (16, 16));
        assert_eq!(fallback.rgba(), table_icon("").rgba());
    }
}
