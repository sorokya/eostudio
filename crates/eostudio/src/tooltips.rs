//! Project tree tooltip content (M4.5 F4/F7a).
//!
//! bevel's rich `Tooltip` supports an optional picture above or beside text
//! lines, and `TreeView::tooltip_for` evaluates a node's tooltip lazily on
//! hover. The app builds the key record details here and resolves the record's
//! full-size graphic (item inventory icon, NPC standing frame, spell icon)
//! through the schema `graphic:<file>` roles; the tree context caches decoded
//! images.

use eostudio_core::gfx_ids;
use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_core::schema::{Role, Schema};
use eostudio_render::BitmapSource;
use eostudio_render::effect_timing;
use eostudio_render::effects::record_icon_bitmap;

use crate::bitmap_source::AppBitmapSource;
use crate::gfx_preview::{self, ImageSpec};

/// Key details for a record, used by a project tree tooltip.
pub fn record_tooltip(
    project: &Project,
    refs: Option<&RefIndex>,
    table: &str,
    key: &Key,
) -> String {
    let Some(schema) = project.schema(table) else {
        return key.as_str().to_owned();
    };
    let Some(record) = project
        .tables
        .get(table)
        .and_then(|records| records.get(key))
    else {
        return key.as_str().to_owned();
    };
    let name = record
        .get(
            &schema
                .fields
                .iter()
                .find(|field| field.role(&Role::Name))
                .map(|field| field.name.clone())
                .unwrap_or_else(|| "name".to_owned()),
        )
        .and_then(|value| match value {
            Value::Str(text) if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_else(|| key.as_str().to_owned());
    let mut lines = vec![name, format!("{table}/{key}")];
    let field_text = |name: &str| -> Option<String> {
        let field = schema.fields.iter().find(|field| field.name == name)?;
        match record.get(name)? {
            Value::Int(value) => Some(format!("{}: {}", field_label(field), value)),
            Value::Enum(value) => Some(format!("{}: {}", field_label(field), value)),
            Value::Str(value) if !value.is_empty() => {
                Some(format!("{}: {}", field_label(field), value))
            }
            _ => None,
        }
    };
    match table {
        "items" => {
            for field in [
                "type",
                "subtype",
                "weight",
                "level_requirement",
                "class_requirement",
                "graphic_id",
                "spec1",
            ] {
                if let Some(text) = field_text(field) {
                    lines.push(text);
                }
            }
        }
        "npcs" => {
            for field in ["type", "level", "hp", "experience", "graphic_id"] {
                if let Some(text) = field_text(field) {
                    lines.push(text);
                }
            }
            let drop_count = project
                .attached
                .get("drops")
                .and_then(|owners| owners.get(key))
                .map(|records| {
                    records
                        .iter()
                        .map(|record| match record.get("drops") {
                            Some(Value::List(rows)) => rows.len(),
                            _ => 0,
                        })
                        .sum::<usize>()
                })
                .unwrap_or(0);
            lines.push(format!("Drops: {drop_count}"));
        }
        "spells" => {
            for field in [
                "type",
                "tp_cost",
                "min_damage",
                "max_damage",
                "hp_heal",
                "icon_id",
                "graphic_id",
            ] {
                if let Some(text) = field_text(field) {
                    lines.push(text);
                }
            }
        }
        "classes" => {
            for field in ["str", "intl", "wis", "agi", "con", "cha"] {
                if let Some(text) = field_text(field) {
                    lines.push(text);
                }
            }
        }
        _ => {
            for field in schema.fields.iter().take(6) {
                if let Some(text) = field_text(&field.name) {
                    lines.push(text);
                }
            }
        }
    }
    if let Some(refs) = refs {
        let used = refs.refs_to(table, key).len();
        lines.push(format!("Used by: {used} record(s)"));
    }
    lines.join("\n")
}

fn field_label(field: &eostudio_core::schema::Field) -> String {
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| crate::editor::record::humanize_name(&field.name))
}

/// The graphic field role on a record schema, if any.
#[allow(dead_code)]
pub fn record_graphic_role(schema: &Schema) -> Option<&Role> {
    schema.fields.iter().find_map(|field| {
        field
            .roles
            .iter()
            .find(|role| matches!(role, Role::Graphic(Some(_))))
    })
}

/// The full-size image spec for a record, or `None` when the table has no
/// graphic role (classes, shops, inns and skill masters have none).
///
/// Items resolve to their inventory icon (`gfx023`), NPCs to their standing
/// frame (`gfx021`, down direction), spells to their `gfx025` icon frame and
/// effect graphics to the first frame of their base layer.
pub fn record_image_spec(
    project: &Project,
    source: &AppBitmapSource,
    table: &str,
    key: &Key,
) -> Option<ImageSpec> {
    let schema = project.schema(table)?;
    let record = project.tables.get(table)?.get(key)?;
    for field in &schema.fields {
        let Some(file) = field.roles.iter().find_map(|role| match role {
            Role::Graphic(Some(file)) => Some(file.as_str()),
            _ => None,
        }) else {
            continue;
        };
        let Some(Value::Int(raw)) = record.get(&field.name) else {
            continue;
        };
        let Some((bitmap, rect)) = record_icon_bitmap(file, *raw) else {
            continue;
        };
        let mut crop = rect.map(|rect| (rect.x, rect.y, rect.width, rect.height));
        if file == gfx_ids::GFX_EFFECTS
            && crop.is_none()
            && let Ok(effect_id) = u8::try_from(*raw - 1)
            && let Some(timing) = effect_timing(effect_id)
            && let Some((width, height)) = source.size(bitmap)
            && let Some(frame) =
                gfx_ids::effect_frame_rect(width, height, u32::from(timing.frames.max(1)), 0)
        {
            crop = Some((
                frame.x as i32,
                frame.y as i32,
                frame.width as i32,
                frame.height as i32,
            ));
        }
        return Some(ImageSpec {
            bitmap,
            crop,
            key_pixel: false,
        });
    }
    None
}

/// The full-size keyed image for a record's graphic, if it has one.
#[allow(dead_code)]
pub fn record_full_image(
    project: &Project,
    source: &AppBitmapSource,
    table: &str,
    key: &Key,
) -> Option<bevel::Image> {
    let spec = record_image_spec(project, source, table, key)?;
    gfx_preview::full_image(&spec, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::project::Project;

    #[test]
    fn tooltip_text_mentions_key_fields() {
        let mut project = Project::from_preset("0.3.x", "Tips", "0.3.x").expect("project");
        let schema = project.schema("items").expect("items").clone();
        let mut item = eostudio_core::record::default_record(&schema);
        item.insert("name".to_owned(), Value::Str("Iron Sword".to_owned()));
        item.insert("type".to_owned(), Value::Enum("Weapon".to_owned()));
        item.insert("weight".to_owned(), Value::Int(42));
        project.insert_record("items", Key::new("iron_sword").unwrap(), item);
        let key = Key::new("iron_sword").unwrap();
        let text = record_tooltip(&project, None, "items", &key);
        assert!(text.contains("Iron Sword"), "{text}");
        assert!(text.contains("Type: Weapon"), "{text}");
        assert!(text.contains("Weight: 42"), "{text}");
    }
}
