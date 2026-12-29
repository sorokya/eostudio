//! Draws a GUI screen with the shared client renderer and sample contents
//! taken from the project's records and string tables.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use bevel::Image;
use eostudio_core::gui::{self, Condition, GuiData, GuiState, GuiValue, ValueDef, ValueType};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::Value;
use eostudio_core::schema::Role;
use eostudio_formats::client::edf_project_from_toml;
use eostudio_render::BitmapSource;
use eostudio_render::gui::{GuiFonts, paint};

use crate::bitmap_source::AppBitmapSource;

static FONTS: OnceLock<Result<GuiFonts, String>> = OnceLock::new();

fn fonts() -> Option<&'static GuiFonts> {
    FONTS
        .get_or_init(|| GuiFonts::new(crate::fonts::FALLBACK, crate::fonts::UI_SANS))
        .as_ref()
        .ok()
}

/// The project's string words resolved through `gui/texts.toml`, e.g.
/// `game.BuyItemS` -> "Buy item(s)".
pub fn gui_texts(project: &Project, data: &GuiData) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut tables: BTreeMap<u32, Option<Vec<String>>> = BTreeMap::new();
    for (key, text) in &data.texts {
        let lines = tables.entry(text.table).or_insert_with(|| {
            let file = format!("strings/dat{:03}.toml", text.table);
            project
                .client_files
                .get(&file)
                .and_then(|bytes| edf_project_from_toml(&file, bytes).ok())
                .map(|edf| edf.lines)
        });
        if let Some(lines) = lines
            && text.line >= 1
            && let Some(word) = lines.get((text.line - 1) as usize)
        {
            out.insert(key.clone(), word.clone());
        }
    }
    out
}

fn record_name(
    record: &eostudio_core::record::Record,
    schema: &eostudio_core::schema::Schema,
    key: &Key,
) -> String {
    let field = schema.fields.iter().find(|field| field.role(&Role::Name));
    field
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
            _ => None,
        })
        .unwrap_or_else(|| key.as_str().to_owned())
}

/// A project record sample used when building preview contents.
#[derive(Debug, Clone)]
pub struct SampleItem {
    pub key: Option<Key>,
    pub name: String,
    pub graphic: i64,
    pub type_value: i64,
    pub price: i64,
}

fn sample_items(project: &Project) -> Vec<SampleItem> {
    let Some(records) = project.tables.get("items") else {
        return Vec::new();
    };
    let Some(schema) = project.schema("items") else {
        return Vec::new();
    };
    let name_field = schema.fields.iter().find(|field| field.role(&Role::Name));
    let graphic_field = schema
        .fields
        .iter()
        .find(|field| matches!(field.roles.first(), Some(Role::Graphic(_))));
    let mut keys: Vec<&Key> = records.keys().collect();
    keys.sort_by(|left, right| {
        let lock = project.lock.table("items");
        let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
        let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
        lid.cmp(&rid)
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys.into_iter()
        .filter_map(|key| {
            let record = records.get(key)?;
            let name = name_field
                .and_then(|field| match record.get(&field.name) {
                    Some(Value::Str(name)) if !name.trim().is_empty() => Some(name.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| key.as_str().to_owned());
            let graphic = graphic_field
                .and_then(|field| match record.get(&field.name) {
                    Some(Value::Int(value)) => Some(*value),
                    _ => None,
                })
                .unwrap_or(1);
            let type_value = match record.get("type") {
                Some(Value::Enum(name)) => schema
                    .enum_def("ItemType")
                    .and_then(|def| def.value(name))
                    .unwrap_or(0),
                Some(Value::Int(value)) => *value,
                _ => 0,
            };
            Some(SampleItem {
                key: Some((*key).clone()),
                name,
                graphic,
                type_value,
                price: 0,
            })
        })
        .collect()
}

fn first_other_name(project: &Project, table: &str) -> Option<String> {
    let records = project.tables.get(table)?;
    let schema = project.schema(table)?;
    let mut keys: Vec<&Key> = records.keys().collect();
    keys.sort_by(|left, right| {
        let lock = project.lock.table(table);
        let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
        let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
        lid.cmp(&rid)
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys.into_iter().find_map(|key| {
        let record = records.get(key)?;
        let name = record_name(record, schema, key);
        (!name.trim().is_empty() && name != key.as_str()).then_some(name)
    })
}

fn item_entry(item: &SampleItem, index: usize, long: bool) -> BTreeMap<String, GuiValue> {
    let mut map = BTreeMap::new();
    if let Some(key) = &item.key {
        map.insert(
            "_item.key".to_owned(),
            GuiValue::Text(key.as_str().to_owned()),
        );
    }
    map.insert("item.name".to_owned(), GuiValue::Text(item.name.clone()));
    map.insert(
        "item.icon".to_owned(),
        GuiValue::Number(item.graphic.max(1)),
    );
    map.insert(
        "item.graphic".to_owned(),
        GuiValue::Number(item.graphic.max(1)),
    );
    map.insert(
        "item.price".to_owned(),
        GuiValue::Number(if item.price > 0 {
            item.price
        } else {
            5 + index as i64 * 3
        }),
    );
    map.insert(
        "item.amount".to_owned(),
        GuiValue::Number(if long { 1 + (index as i64 % 5) } else { 1 }),
    );
    map.insert(
        "item.shown_amount".to_owned(),
        GuiValue::Number(if long { 1 + (index as i64 % 5) } else { 1 }),
    );
    map.insert("item.owned".to_owned(), GuiValue::Number(1));
    map.insert("item.type".to_owned(), GuiValue::Number(item.type_value));
    map.insert("item.gender".to_owned(), GuiValue::Flag(false));
    map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
    map.insert("item.highlight".to_owned(), GuiValue::Flag(false));
    map.insert("item.is_result".to_owned(), GuiValue::Flag(false));
    map.insert("item.blocked".to_owned(), GuiValue::Flag(false));
    map
}

fn list_value(
    _data: &GuiData,
    def: &ValueDef,
    items: &[SampleItem],
    skills: &[String],
    count: usize,
) -> GuiValue {
    let rows: Vec<GuiValue> = match def.key.as_str() {
        "menu.credits_lines" => {
            let lines = [
                ("Endless Online", "t"),
                ("A world of adventure", "h"),
                ("Original design and code", "n"),
                ("Thank you for playing", "s"),
            ];
            lines
                .iter()
                .take(count)
                .enumerate()
                .map(|(index, (text, style))| {
                    let mut map = BTreeMap::new();
                    map.insert("item.text".to_owned(), GuiValue::Text((*text).to_owned()));
                    map.insert("item.style".to_owned(), GuiValue::Text((*style).to_owned()));
                    map.insert(
                        "item.y".to_owned(),
                        GuiValue::Number(420 - index as i64 * 14),
                    );
                    GuiValue::Map(map)
                })
                .collect()
        }
        "menu.text_lines" => {
            let lines = [
                "Welcome to Endless Online!",
                "Create an account to begin your adventure.",
                "Choose a name for your character and a class.",
                "You can change these later.",
            ];
            lines
                .iter()
                .take(count)
                .map(|text| {
                    let mut map = BTreeMap::new();
                    map.insert("item.text".to_owned(), GuiValue::Text((*text).to_owned()));
                    GuiValue::Map(map)
                })
                .collect()
        }
        "bank.rows" => {
            let rows = [
                ("Deposit Gold", "Put gold in the bank"),
                ("Withdraw Gold", "Take gold out of the bank"),
                ("Upgrade Locker", "1000 gold"),
            ];
            rows.iter()
                .take(count.min(3))
                .enumerate()
                .map(|(index, (title, detail))| {
                    let mut map = BTreeMap::new();
                    map.insert("item.title".to_owned(), GuiValue::Text((*title).to_owned()));
                    map.insert(
                        "item.detail".to_owned(),
                        GuiValue::Text((*detail).to_owned()),
                    );
                    map.insert(
                        "item.icon".to_owned(),
                        GuiValue::Number(items.get(index).map_or(1, |item| item.graphic.max(1))),
                    );
                    map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
                    GuiValue::Map(map)
                })
                .collect()
        }
        "form.rows" => {
            let rows = [
                ("Guild Tag", "ABC"),
                ("Guild Name", "Adventurers"),
                ("Description", "A friendly guild."),
                ("Recruiter", ""),
                ("Rank", "1"),
            ];
            rows.iter()
                .take(count.max(5))
                .enumerate()
                .map(|(index, (label, text))| {
                    let mut map = BTreeMap::new();
                    map.insert("item.label".to_owned(), GuiValue::Text((*label).to_owned()));
                    map.insert("item.text".to_owned(), GuiValue::Text((*text).to_owned()));
                    map.insert("item.filter".to_owned(), GuiValue::Number(0));
                    map.insert("item.max_length".to_owned(), GuiValue::Number(24));
                    map.insert("item.case".to_owned(), GuiValue::Number(0));
                    map.insert("item.password".to_owned(), GuiValue::Flag(false));
                    map.insert("item.visible".to_owned(), GuiValue::Flag(index < 3));
                    GuiValue::Map(map)
                })
                .collect()
        }
        "stat.metrics" => {
            let labels = [
                ("Current Experience", "1250"),
                ("Experience to Next Level", "1000"),
                ("Experience Remaining", "750"),
                ("Session Experience", "250"),
                ("Experience per Hour", "12000"),
                ("Session per Hour", "8000"),
                ("Best Experience Gain", "500"),
                ("Last Experience Gain", "120"),
            ];
            labels
                .iter()
                .take(count.max(8))
                .enumerate()
                .map(|(index, (label, value))| {
                    let mut map = BTreeMap::new();
                    map.insert("item.label".to_owned(), GuiValue::Text((*label).to_owned()));
                    map.insert(
                        "item.value".to_owned(),
                        GuiValue::Number(value.parse().unwrap_or(index as i64)),
                    );
                    map.insert("item.second".to_owned(), GuiValue::Flag(index < 3));
                    GuiValue::Map(map)
                })
                .collect()
        }
        "learn.skill_list" | "spells" => skills
            .iter()
            .take(count)
            .enumerate()
            .map(|(index, name)| {
                let mut map = BTreeMap::new();
                map.insert("item.name".to_owned(), GuiValue::Text(name.clone()));
                map.insert("item.icon".to_owned(), GuiValue::Number(1 + index as i64));
                map.insert("item.level".to_owned(), GuiValue::Number(1 + index as i64));
                map.insert(
                    "item.price".to_owned(),
                    GuiValue::Number(100 * (index as i64 + 1)),
                );
                map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
                GuiValue::Map(map)
            })
            .collect(),
        "learn.text_lines" => {
            let lines = ["Skill details", "Class: All", "Level: 1", "Price: 100 gold"];
            lines
                .iter()
                .take(count.max(4))
                .map(|text| {
                    let mut map = BTreeMap::new();
                    map.insert("item.text".to_owned(), GuiValue::Text((*text).to_owned()));
                    map.insert("item.link".to_owned(), GuiValue::Flag(false));
                    map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
                    map.insert("item.right_text".to_owned(), GuiValue::Text(String::new()));
                    map.insert("item.unknown_right".to_owned(), GuiValue::Flag(false));
                    GuiValue::Map(map)
                })
                .collect()
        }
        "crafter.ingredients" => {
            let total = count.clamp(3, 5);
            (0..total)
                .map(|index| {
                    let item = items.get(index).cloned().unwrap_or(SampleItem {
                        key: None,
                        name: format!("Ingredient {}", index + 1),
                        graphic: 1,
                        type_value: 0,
                        price: 0,
                    });
                    let mut map = item_entry(&item, index, false);
                    map.insert(
                        "item.is_result".to_owned(),
                        GuiValue::Flag(index + 1 == total),
                    );
                    map.insert("item.owned".to_owned(), GuiValue::Number(2));
                    map
                })
                .map(GuiValue::Map)
                .collect()
        }
        "musician.notes" => (0..count.max(36))
            .map(|index| {
                let mut map = BTreeMap::new();
                map.insert(
                    "item.note".to_owned(),
                    GuiValue::Number((index % 36) as i64 + 1),
                );
                map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
                GuiValue::Map(map)
            })
            .collect(),
        "barber.styles" => (0..count.max(16))
            .map(|index| {
                let mut map = BTreeMap::new();
                map.insert("item.style".to_owned(), GuiValue::Number(index as i64 + 1));
                map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
                GuiValue::Map(map)
            })
            .collect(),
        "hotkeys.left_slots" | "hotkeys.right_slots" => (0..count.max(8))
            .enumerate()
            .map(|(index, _)| {
                let item = items.get(index);
                let mut map = BTreeMap::new();
                map.insert(
                    "item.kind".to_owned(),
                    GuiValue::Number(if item.is_some() { 1 } else { 0 }),
                );
                map.insert(
                    "item.name".to_owned(),
                    GuiValue::Text(item.map_or_else(String::new, |item| item.name.clone())),
                );
                map.insert("item.icon".to_owned(), GuiValue::Number(1));
                map.insert(
                    "item.graphic".to_owned(),
                    GuiValue::Number(item.map_or(0, |item| item.graphic.max(1))),
                );
                map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
                map.insert(
                    "item.type".to_owned(),
                    GuiValue::Number(item.map_or(0, |item| item.type_value)),
                );
                map.insert("item.slot_frame".to_owned(), GuiValue::Flag(item.is_some()));
                map.insert("item.sub_graphic".to_owned(), GuiValue::Number(0));
                GuiValue::Map(map)
            })
            .collect(),
        _ => items
            .iter()
            .take(count)
            .enumerate()
            .map(|(index, item)| GuiValue::Map(item_entry(item, index, count > 5)))
            .collect(),
    };
    GuiValue::List(rows)
}

fn default_list_count(key: &str) -> usize {
    match key {
        "musician.notes" => 36,
        "barber.styles" => 16,
        "hotkeys.left_slots" | "hotkeys.right_slots" => 8,
        "bank.rows" => 3,
        "form.rows" => 5,
        "stat.metrics" => 8,
        "locker.items" => 8,
        "crafter.ingredients" => 4,
        "menu.credits_lines" => 4,
        "menu.text_lines" => 4,
        "learn.skill_list" => 5,
        _ => 5,
    }
}

/// Fills sample contents into `state` from project records.
pub fn fill_samples(
    state: &mut GuiState,
    data: &GuiData,
    project: &Project,
    empty_lists: bool,
    long_lists: bool,
    texts: &BTreeMap<String, String>,
) {
    let items = sample_items(project);
    let skills: Vec<String> = project
        .tables
        .get("spells")
        .map(|records| {
            let schema = project.schema("spells");
            let mut keys: Vec<&Key> = records.keys().collect();
            keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
            keys.into_iter()
                .filter_map(|key| {
                    let record = records.get(key)?;
                    let schema = schema?;
                    Some(record_name(record, schema, key))
                })
                .collect()
        })
        .unwrap_or_default();
    let first_item = items
        .first()
        .map(|item| item.name.clone())
        .unwrap_or_else(|| "Apple".to_owned());
    let first_npc = first_other_name(project, "npcs").unwrap_or_else(|| "Shop Keeper".to_owned());
    let first_class = first_other_name(project, "classes").unwrap_or_else(|| "Novice".to_owned());
    for def in data.values.values() {
        let is_empty = def.sample.as_ref().is_some_and(GuiValue::is_empty);
        let sample = match def.kind {
            ValueType::List => {
                if empty_lists {
                    GuiValue::List(Vec::new())
                } else if let Some(GuiValue::List(rows)) = &def.sample {
                    // Built-in sample rows carry the right sprite keys, colours and
                    // positions (chat line icons, status icon places, cleared actor
                    // overlays). Only extend them for the Long List preview.
                    let mut rows = rows.clone();
                    if long_lists && !rows.is_empty() {
                        let wanted = default_list_count(&def.key).max(rows.len()).max(9);
                        let original = rows.clone();
                        while rows.len() < wanted {
                            let next = original[rows.len() % original.len()].clone();
                            rows.push(next);
                        }
                    } else if long_lists && rows.is_empty() {
                        let count = default_list_count(&def.key).max(9);
                        rows = match list_value(data, def, &items, &skills, count) {
                            GuiValue::List(rows) => rows,
                            _ => Vec::new(),
                        };
                    }
                    GuiValue::List(rows)
                } else {
                    let count = if long_lists {
                        default_list_count(&def.key).max(9)
                    } else {
                        default_list_count(&def.key)
                    };
                    list_value(data, def, &items, &skills, count)
                }
            }
            ValueType::Text => {
                if let Some(GuiValue::Text(value)) = &def.sample
                    && !value.is_empty()
                {
                    GuiValue::Text(value.clone())
                } else {
                    GuiValue::Text(sample_text(
                        project,
                        &def.key,
                        &def.name,
                        &first_item,
                        &first_npc,
                        &first_class,
                        &skills,
                    ))
                }
            }
            ValueType::Number => {
                if let Some(GuiValue::Number(value)) = &def.sample {
                    GuiValue::Number(*value)
                } else {
                    GuiValue::Number(sample_number(&def.key, items.len(), skills.len()))
                }
            }
            ValueType::Flag => {
                if let Some(GuiValue::Flag(value)) = &def.sample {
                    GuiValue::Flag(*value)
                } else {
                    GuiValue::Flag(sample_flag(&def.key))
                }
            }
            ValueType::Graphic => {
                if let Some(value) = &def.sample {
                    value.clone()
                } else if let Some(choice) = def.choices.first() {
                    GuiValue::Text(choice.clone())
                } else {
                    GuiValue::Number(items.first().map_or(1, |item| item.graphic.max(1)))
                }
            }
            ValueType::Figure => {
                let mut map = BTreeMap::new();
                let name = match def.key.as_str() {
                    "menu.character_1" => "Aeven",
                    "menu.character_2" => "Eos",
                    "menu.character_3" => "Lea",
                    _ => "Aeven",
                };
                map.insert("name".to_owned(), GuiValue::Text(name.to_owned()));
                map.insert("number".to_owned(), GuiValue::Number(1));
                map.insert("badge".to_owned(), GuiValue::Number(1));
                map.insert("occupied".to_owned(), GuiValue::Flag(true));
                map.insert("direction".to_owned(), GuiValue::Number(0));
                GuiValue::Map(map)
            }
            ValueType::Choice => {
                if let Some(value) = &def.sample {
                    value.clone()
                } else if let Some(page) = def.key.strip_suffix(".page") {
                    data.screens
                        .get(page)
                        .and_then(|screen| screen.pages.first())
                        .map(|page| GuiValue::Text(page.clone()))
                        .unwrap_or(GuiValue::Text(String::new()))
                } else {
                    GuiValue::Text(sample_choice(&def.key))
                }
            }
            ValueType::Color => def.sample.clone().unwrap_or(GuiValue::Text(String::new())),
        };
        if def.kind == ValueType::Text && is_empty && def.key.starts_with("menu.loading") {
            continue;
        }
        state.values.insert(def.key.clone(), sample);
    }
    // Derived counts that follow the sample lists.
    let count_of = |state: &GuiState, key: &str| -> i64 {
        match state.values.get(key) {
            Some(GuiValue::List(rows)) => rows.len() as i64,
            _ => 0,
        }
    };
    let shop_items = count_of(state, "shop.items");
    for (key, value) in [
        ("shop.buy_count", shop_items),
        ("shop.sell_count", shop_items),
        ("shop.craft_count", 0),
        ("locker.count", count_of(state, "locker.items")),
        ("trade.own_count", count_of(state, "trade.own_items")),
        (
            "trade.partner_count",
            count_of(state, "trade.partner_items"),
        ),
        ("learn.skill_count", count_of(state, "learn.skill_list")),
        ("learn.known_count", 2),
        ("hotkeys.slot_count", 3),
        ("crafter.ingredient_count", 3),
        ("crafter.max_crafts", 1),
        ("barber.style_count", 20),
        ("barber.price", 100),
        ("bank.gold", 1500),
        ("menu.account_progress", 128),
        ("game.amount_max", 99),
        ("game.form_row_count", 3),
        ("jukebox.selected_song", 0),
    ] {
        if data.values.contains_key(key) {
            state.values.insert(key.to_owned(), GuiValue::Number(value));
        }
    }
    for (key, value) in [
        ("menu.character_1", "Aeven"),
        ("menu.character_2", "Eos"),
        ("menu.character_3", "Lea"),
    ] {
        if let Some(GuiValue::Map(map)) = state.values.get_mut(key) {
            map.insert("name".to_owned(), GuiValue::Text(value.to_owned()));
        }
    }
    // Cache resolved strings for templates and message lookups.
    state.texts = texts.clone();
}

fn sample_choice(key: &str) -> String {
    match key {
        "game.amount_box_kind" => "shop-buy".to_owned(),
        "game.form_kind" => "guild-create".to_owned(),
        "game.input_box_kind" => "add-friend".to_owned(),
        "learn.page" => "menu".to_owned(),
        _ => String::new(),
    }
}

fn sample_text(
    project: &Project,
    key: &str,
    name: &str,
    first_item: &str,
    first_npc: &str,
    first_class: &str,
    skills: &[String],
) -> String {
    let _ = project;
    match key {
        "menu.version_line" => "v0.3.29K -h: localhost".to_owned(),
        "menu.loading.tip" => "Make sure no one is watching you type your password.".to_owned(),
        "shop.npc_name" | "learn.npc_name" => first_npc.to_owned(),
        "crafter.result_name" | "game.amount_item_name" => first_item.to_owned(),
        "game.amount_text" | "game.input_text" => "5".to_owned(),
        "game.form_title" | "menu.message.title" => "Notice".to_owned(),
        "game.message_title" => "Message".to_owned(),
        "game.large_box_title" => "Crafting".to_owned(),
        "game.form_caption" => "Enter your guild details.".to_owned(),
        "game.input_prompt1" => "Who do you want to add?".to_owned(),
        "game.input_prompt2" => "Enter a name.".to_owned(),
        "game.message_line1" | "game.large_box_line1" | "menu.message.line_1" => {
            "Welcome to Endless Online!".to_owned()
        }
        "game.message_line2" | "game.large_box_line2" | "menu.message.line_2" => {
            "Press OK to continue.".to_owned()
        }
        "game.large_box_line3" => "Have fun and be kind to other players.".to_owned(),
        "game.form_row_text1" => "ABC".to_owned(),
        "game.form_row_text2" => "Adventurers".to_owned(),
        "game.form_row_text3" => "A friendly guild.".to_owned(),
        "game.form_row_text4" | "game.form_row_text5" => String::new(),
        "trade.own_name" => "Aeven".to_owned(),
        "trade.partner_name" | "paperdoll.partner_name" | "jukebox.requester_name" => {
            "Eos".to_owned()
        }
        "trade.own_status" | "trade.partner_status" => "Trading".to_owned(),
        "locker.title" => "Private Locker".to_owned(),
        "jukebox.status_text" => "Jukebox is ready.".to_owned(),
        "jukebox.song_name" => "Song 1".to_owned(),
        "paperdoll.player_name" => "Aeven".to_owned(),
        "paperdoll.class_name" => first_class.to_owned(),
        "paperdoll.title" => "Adventurer".to_owned(),
        "paperdoll.guild_name" => "Explorers".to_owned(),
        "paperdoll.guild_rank_name" => "Member".to_owned(),
        "paperdoll.home_name" => "Aeven".to_owned(),
        "bank.gold_name" | "barber.gold_name" | "jukebox.gold_name" => "gold".to_owned(),
        "game.player_menu_name" => first_npc.to_owned(),
        k if k.contains("password") || k.ends_with("_password") => "password".to_owned(),
        k if k.contains("email") => "aeven@example.com".to_owned(),
        k if k.contains("account_name") || k.contains("character.name") => "Aeven".to_owned(),
        k if k.contains("code") => "ABCD".to_owned(),
        k if k.ends_with("_name") || k.ends_with(".name") => {
            if k.starts_with("learn.") || k.starts_with("spell") {
                skills
                    .first()
                    .cloned()
                    .unwrap_or_else(|| first_item.to_owned())
            } else {
                first_item.to_owned()
            }
        }
        _ => name.to_owned(),
    }
}

fn sample_number(key: &str, item_count: usize, _skill_count: usize) -> i64 {
    match key {
        "menu.loading.frame" => 0,
        "menu.password_grid.grid_column" => 1,
        "menu.password_grid.grid_row" => 1,
        "menu.preview.hair_style" | "barber.hair_style" => 1,
        "menu.preview.hair_style_count" => 20,
        "menu.preview.skin_count" => 12,
        "menu.preview.hair_style_column" => 1,
        "game.amount_slider_offset" => 40,
        "game.form_thumb_offset" => 0,
        "paperdoll.armor_offset_x"
        | "paperdoll.armor_offset_y"
        | "paperdoll.weapon_offset_x"
        | "paperdoll.weapon_offset_y"
        | "paperdoll.shield_offset_x"
        | "paperdoll.shield_offset_y"
        | "paperdoll.head_offset_x"
        | "paperdoll.head_offset_y" => 0,
        "crafter.blink_counter" => 0,
        "menu.text.scroll_offset" => 0,
        "menu.text.scrollbar_position" => 0,
        _ if key.ends_with("_offset") => 0,
        _ if key.ends_with("_max") => 64,
        _ if key.ends_with("_count") || key.ends_with("_number") => item_count.min(5) as i64,
        _ => 0,
    }
}

fn sample_flag(key: &str) -> bool {
    matches!(
        key,
        "menu.credits_running"
            | "menu.message.shows_image"
            | "menu.preview.hair_style_visible"
            | "menu.preview.next_hair_page"
            | "game.message_visible"
            | "game.large_box_visible"
            | "game.player_menu_visible"
            | "paperdoll.is_own_character"
            | "crafter.can_craft"
            | "jukebox.is_playing"
            | "jukebox.requester_shown"
            | "shop.has_craft_items"
    )
}

/// Builds the automatic preview list for a screen: its explicit previews
/// plus the screen's pages, a hover state, empty and long lists.
pub fn preview_list(data: &GuiData, screen_key: &str) -> Vec<gui::Preview> {
    let Some(screen) = data.screens.get(screen_key) else {
        return Vec::new();
    };
    let mut out: Vec<gui::Preview> = Vec::new();
    let push_unique = |out: &mut Vec<gui::Preview>, mut preview: gui::Preview| {
        preview.name = crate::display::title_case_label(&preview.name.replace(['-', '_'], " "));
        if !out
            .iter()
            .any(|existing| existing.name.eq_ignore_ascii_case(&preview.name))
        {
            out.push(preview);
        }
    };
    for preview in &screen.previews {
        push_unique(&mut out, preview.clone());
    }
    if out.is_empty() {
        out.push(gui::Preview {
            main: false,
            name: "Sample".to_owned(),
            hover: None,
            hovers: Vec::new(),
            pressed: None,
            focused: None,
            open: vec![screen_key.to_owned()],
            values: BTreeMap::new(),
        });
    }
    for page in &screen.pages {
        let mut values = BTreeMap::new();
        values.insert(format!("{screen_key}.page"), GuiValue::Text(page.clone()));
        push_unique(
            &mut out,
            gui::Preview {
                main: false,
                name: crate::display::title_case_label(page),
                hover: None,
                hovers: Vec::new(),
                pressed: None,
                focused: None,
                open: vec![screen_key.to_owned()],
                values,
            },
        );
    }
    if let Some(hovered) = first_hover_target(screen) {
        let mut values = BTreeMap::new();
        if let Some(first_page) = screen.pages.first() {
            values.insert(
                format!("{screen_key}.page"),
                GuiValue::Text(first_page.clone()),
            );
        }
        push_unique(
            &mut out,
            gui::Preview {
                main: false,
                name: "Hover".to_owned(),
                hover: Some(hovered.clone()),
                hovers: vec![hovered],
                pressed: None,
                focused: None,
                open: vec![screen_key.to_owned()],
                values,
            },
        );
    }
    if screen
        .elements
        .iter()
        .any(|element| element.kind == gui::ElementKind::List)
    {
        push_unique(
            &mut out,
            gui::Preview {
                main: false,
                name: "Empty".to_owned(),
                hover: None,
                hovers: Vec::new(),
                pressed: None,
                focused: None,
                open: vec![screen_key.to_owned()],
                values: BTreeMap::new(),
            },
        );
        push_unique(
            &mut out,
            gui::Preview {
                main: false,
                name: "Long List".to_owned(),
                hover: None,
                hovers: Vec::new(),
                pressed: None,
                focused: None,
                open: vec![screen_key.to_owned()],
                values: BTreeMap::new(),
            },
        );
    }
    out
}
fn first_hover_target(screen: &gui::Screen) -> Option<String> {
    fn from_condition(condition: &Condition) -> Option<String> {
        match condition {
            Condition::All(items) | Condition::Any(items) => items.iter().find_map(from_condition),
            Condition::Test(test) => match &test.subject {
                gui::Subject::Hovered(id) => Some(id.clone()),
                _ => None,
            },
        }
    }
    screen
        .elements
        .iter()
        .find_map(|element| element.when.iter().find_map(from_condition))
        .or_else(|| {
            screen
                .elements
                .iter()
                .find(|element| element.kind != gui::ElementKind::Group)
                .map(|element| element.id.clone())
        })
}

/// Builds the sample state for one preview of a screen.
/// Re-flows the sample inventory rows into a screen's inventory grid by item
/// size, like Try It does, so previews of smaller grids never overlap items.
fn fit_inventory_sample(data: &GuiData, screen_key: &str, state: &mut GuiState) {
    let Some(screen) = data.screens.get(screen_key) else {
        return;
    };
    let Some(grid) = screen.elements.iter().find(|element| {
        element.kind == gui::ElementKind::List
            && element.source.as_deref() == Some("inventory.items")
            && element.flow == Some(gui::ListFlow::Inventory)
    }) else {
        return;
    };
    let columns = grid.columns.unwrap_or(17).max(1) as usize;
    let rows = grid.rows.unwrap_or(4).max(1) as usize;
    let Some(GuiValue::List(entries)) = state.values.get("inventory.items").cloned() else {
        return;
    };
    let count = |map: &BTreeMap<String, GuiValue>, key: &str| {
        map.get(key)
            .and_then(GuiValue::as_number)
            .unwrap_or(0)
            .max(0) as usize
    };
    let mut occupied = vec![vec![false; columns]; rows];
    let fits =
        |occupied: &[Vec<bool>], column: usize, row: usize, span_cols: usize, span_rows: usize| {
            column + span_cols <= columns
                && row + span_rows <= rows
                && (row..row + span_rows)
                    .all(|y| (column..column + span_cols).all(|x| !occupied[y][x]))
        };
    let mut placed = Vec::new();
    for entry in entries {
        let GuiValue::Map(mut map) = entry else {
            continue;
        };
        let span_cols = count(&map, "item.columns").max(1);
        let span_rows = count(&map, "item.rows").max(1);
        let original_col = count(&map, "item.column");
        let original_row = count(&map, "item.row");
        let place = if fits(&occupied, original_col, original_row, span_cols, span_rows) {
            Some((original_col, original_row))
        } else {
            let mut found = None;
            'search: for row in 0..rows {
                for column in 0..columns {
                    if fits(&occupied, column, row, span_cols, span_rows) {
                        found = Some((column, row));
                        break 'search;
                    }
                }
            }
            found
        };
        let Some((column, row)) = place else {
            continue;
        };
        for row_cells in occupied.iter_mut().skip(row).take(span_rows) {
            for cell in row_cells.iter_mut().skip(column).take(span_cols) {
                *cell = true;
            }
        }
        map.insert("item.column".to_owned(), GuiValue::Number(column as i64));
        map.insert("item.row".to_owned(), GuiValue::Number(row as i64));
        placed.push(GuiValue::Map(map));
    }
    state
        .values
        .insert("inventory.items".to_owned(), GuiValue::List(placed));
}

pub fn preview_state(
    data: &GuiData,
    project: &Project,
    preview: &gui::Preview,
    screen_key: &str,
    empty_lists: bool,
    long_lists: bool,
) -> GuiState {
    let mut state = GuiState::new(data);
    fill_samples(
        &mut state,
        data,
        project,
        empty_lists,
        long_lists,
        &gui_texts(project, data),
    );
    fit_inventory_sample(data, screen_key, &mut state);
    for (key, value) in &preview.values {
        state.values.insert(key.clone(), value.clone());
    }
    state.hovered = preview
        .hover
        .clone()
        .or_else(|| preview.hovers.first().cloned());
    state.hovers = if preview.hovers.is_empty() {
        preview.hover.iter().cloned().collect()
    } else {
        preview.hovers.clone()
    };
    state.pressed = preview.pressed.clone();
    state.focused = preview.focused.clone();
    state.open_screens = if preview.open.is_empty() {
        data.screen_with_behind(screen_key).into_iter().collect()
    } else {
        let mut open = preview.open.clone();
        if !open.iter().any(|key| key == screen_key) {
            open.push(screen_key.to_owned());
        }
        open
    };
    state
}

/// Element ids drawn (or clickable) in one screen preview.
pub fn preview_visible_ids(
    data: &GuiData,
    project: &Project,
    screen_key: &str,
    preview: &gui::Preview,
) -> std::collections::BTreeSet<String> {
    let empty = preview.name == "Empty";
    let long = preview.name == "Long List";
    let state = preview_state(data, project, preview, screen_key, empty, long);
    let evaluation = match fonts() {
        Some(fonts) => gui::evaluate_with_hits_metrics(data, &state, fonts),
        None => gui::evaluate_with_hits(data, &state),
    };
    let mut visible = std::collections::BTreeSet::new();
    for item in evaluation.items {
        visible.insert(item.element);
    }
    for hit in evaluation.hits {
        visible.insert(hit.element);
        if let Some(part) = hit.part {
            visible.insert(part);
        }
    }
    visible
}

/// Renders one screen preview into a bevel image at 1× using the shared
/// client renderer. Layouts and open-screen overlays are resolved for the
/// preview state.
pub fn render_screen(
    data: &GuiData,
    project: &Project,
    source: &AppBitmapSource,
    screen_key: &str,
    preview: &gui::Preview,
) -> Option<Image> {
    let fonts = fonts()?;
    let screen = data.screens.get(screen_key)?;
    let width = screen.rect[2].max(1);
    let height = screen.rect[3].max(1);
    let local;
    let local = if screen.rect[0] == 0
        && screen.rect[1] == 0
        && screen.rect[2] == width
        && screen.rect[3] == height
        && screen.layouts.is_empty()
    {
        data
    } else {
        local = {
            let mut copy = data.clone();
            let local_screen = copy.screens.get_mut(screen_key)?;
            local_screen.rect = [0, 0, width, height];
            local_screen.layouts.clear();
            copy
        };
        &local
    };
    let empty = preview.name == "Empty";
    let long = preview.name == "Long List";
    let state = preview_state(local, project, preview, screen_key, empty, long);
    let items = gui::evaluate_screen_with_metrics(local, screen_key, &state, fonts);
    let rendered = paint(
        &items,
        width as u32,
        height as u32,
        source as &dyn BitmapSource,
        fonts,
    );
    Image::from_rgba(width as u32, height as u32, rendered.pixels).ok()
}

/// Screens drawn dimmed behind a composed window preview.
pub fn backdrop_keys(data: &GuiData, screen_key: &str) -> Vec<String> {
    let Some(screen) = data.screens.get(screen_key) else {
        return Vec::new();
    };
    let mut backdrop: Vec<String> = screen
        .behind
        .iter()
        .filter(|key| key.as_str() != screen_key && data.screens.contains_key(key.as_str()))
        .cloned()
        .collect();
    if backdrop.is_empty() {
        let game_key = if data.screens.contains_key("main") {
            "main"
        } else {
            "main-menu"
        };
        if data.screens.contains_key(game_key) {
            backdrop.push(game_key.to_owned());
        }
    }
    backdrop
}

/// Renders the dimmed game-screen backdrop for a composed window preview.
pub fn game_backdrop(
    data: &GuiData,
    project: &Project,
    source: &AppBitmapSource,
    screen_key: &str,
    preview: &gui::Preview,
) -> Option<Image> {
    let fonts = fonts()?;
    let empty = preview.name == "Empty";
    let long = preview.name == "Long List";
    let state = preview_state(data, project, preview, screen_key, empty, long);
    let mut backdrop_state = state.clone();
    backdrop_state.open_screens = backdrop_keys(data, screen_key);
    let backdrop_items = gui::evaluate_with_metrics(data, &backdrop_state, fonts);
    let mut rendered = eostudio_render::gui::paint(
        &backdrop_items,
        640,
        480,
        source as &dyn BitmapSource,
        fonts,
    );
    for pixel in rendered.pixels.as_chunks_mut::<4>().0 {
        pixel[0] = (u16::from(pixel[0]) * 55 / 100) as u8;
        pixel[1] = (u16::from(pixel[1]) * 55 / 100) as u8;
        pixel[2] = (u16::from(pixel[2]) * 55 / 100) as u8;
    }
    Image::from_rgba(rendered.width, rendered.height, rendered.pixels).ok()
}

/// Paints one window or box preview over an already dimmed game backdrop.
pub fn compose_preview(
    backdrop: &Image,
    data: &GuiData,
    project: &Project,
    source: &AppBitmapSource,
    screen_key: &str,
    preview: &gui::Preview,
) -> Option<Image> {
    let fonts = fonts()?;
    let mut rendered = eostudio_render::Rgba8 {
        width: backdrop.width(),
        height: backdrop.height(),
        pixels: backdrop.rgba().to_vec(),
    };
    let empty = preview.name == "Empty";
    let long = preview.name == "Long List";
    let state = preview_state(data, project, preview, screen_key, empty, long);
    let items = gui::evaluate_screen_with_metrics(data, screen_key, &state, fonts);
    eostudio_render::gui::paint_over(&mut rendered, &items, source as &dyn BitmapSource, fonts);
    Image::from_rgba(rendered.width, rendered.height, rendered.pixels).ok()
}
/// Renders one palette part on a transparent canvas for its palette picture.
pub(crate) fn palette_part_image(
    data: &mut GuiData,
    project: &Project,
    source: &AppBitmapSource,
    elements: &[eostudio_core::gui::Element],
    width: i32,
    height: i32,
) -> Option<Image> {
    let fonts = fonts()?;
    let width = width.max(1);
    let height = height.max(1);
    let template = data.screens.values().next()?.clone();
    let key = "__palette_part__".to_owned();
    let mut screen = template;
    screen.key = key.clone();
    screen.name = "Palette part".to_owned();
    screen.kind = gui::ScreenKind::Screen;
    screen.rect = [0, 0, width, height];
    screen.draggable = None;
    screen.wheel = false;
    screen.behind.clear();
    screen.closes.clear();
    screen.pages.clear();
    screen.when.clear();
    screen.follow = None;
    screen.layouts.clear();
    screen.previews.clear();
    screen.elements = elements.to_vec();
    data.screens.insert(key.clone(), screen);
    let preview = gui::Preview {
        name: "Sample".to_owned(),
        main: false,
        hover: None,
        hovers: Vec::new(),
        pressed: None,
        focused: None,
        open: vec![key.clone()],
        values: BTreeMap::new(),
    };
    let state = preview_state(data, project, &preview, &key, false, false);
    let items = gui::evaluate_screen_with_metrics(data, &key, &state, fonts);
    data.screens.remove(&key);
    let mut rendered = eostudio_render::Rgba8::filled(width as u32, height as u32, [0, 0, 0, 0]);
    eostudio_render::gui::paint_over(&mut rendered, &items, source as &dyn BitmapSource, fonts);
    Image::from_rgba(rendered.width, rendered.height, rendered.pixels).ok()
}

/// Renders a sprite cut-out from the project graphics as a bevel image with
/// the sprite's black color key applied.
pub fn sprite_image(
    data: &GuiData,
    source: &AppBitmapSource,
    sprite_key: &str,
    state: Option<&str>,
) -> Option<Image> {
    let sprite = data.sprites.get(sprite_key)?;
    let rect = state
        .and_then(|state| sprite.states.get(state).copied())
        .unwrap_or(sprite.rect);
    let bitmap = source.pixels(eostudio_render::BitmapRef::new(
        sprite.file as u16,
        sprite.graphic,
    ))?;
    let x0 = rect[0].max(0) as u32;
    let y0 = rect[1].max(0) as u32;
    let width = rect[2].max(0) as u32;
    let height = rect[3].max(0) as u32;
    if width == 0 || height == 0 || x0 + width > bitmap.width || y0 + height > bitmap.height {
        return None;
    }
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let index = (((y0 + y) * bitmap.width + (x0 + x)) * 4) as usize;
            let r = bitmap.pixels[index];
            let g = bitmap.pixels[index + 1];
            let b = bitmap.pixels[index + 2];
            let a = if sprite.transparent == gui::Transparent::Black && r == 0 && g == 0 && b == 0 {
                0
            } else {
                255
            };
            pixels.extend_from_slice(&[r, g, b, a]);
        }
    }
    Image::from_rgba(width, height, pixels).ok()
}
