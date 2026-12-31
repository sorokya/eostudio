//! The Try It document: runs the GUI data with the real project's records and
//! draws the game screen with the client renderer (`docs/gui/format-effects.md`,
//! `eostudio-core/src/gui/run.rs`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use bevel::{
    Align, Bevel, Button, Canvas, CheckBox, Color, Drawing, GroupBox, Handle, Image,
    Key as BevelKey, KeyEvent, Label, ListBox, MouseButton, MouseEvent, MouseKind, Panel, PickList,
    Point, PropertyGrid, PropertyId, PropertyRow, Rect as BevelRect, TimerId, Ui,
    Value as PropValue,
};
use eostudio_core::gui::run::{Contents, GuiRun, MouseButton as RunButton, RunEvent};
use eostudio_core::gui::{self, GuiData, GuiState, GuiValue, ScreenKind};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::Role;
use eostudio_render::gui::{GuiFonts, paint};
use eostudio_render::{
    Appearance, BitmapRef, BitmapSource, CharacterAction, Direction, Equipment, Gender, Rgba8,
};

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::client_view::{ClientPlace, ClientSubject, ClientView};
use crate::documents::DocKey;
use crate::gui_doc::render;
use crate::msg::{GuiMsg, Msg};
use crate::outfit::{OutfitSettings, OutfitSlot, resolve_item_doll};
use crate::shell::status;
use eostudio::table_icons::table_icon;

const MAP_GFX: u16 = u16::MAX - 1;
const MAP_RESOURCE: u32 = 1;
const LOG_LIMIT: usize = 100;
const TOOLBAR_HEIGHT: i32 = 30;
const BOTTOM_HEIGHT: i32 = 104;
const MIN_LOG_HEIGHT: i32 = 60;
const LOG_SPLITTER_HEIGHT: i32 = 4;
const COLLAPSED_SIDE_WIDTH: i32 = 26;
const SIDE_WIDTH: i32 = 232;
const SCREEN_WIDTH: i32 = 640;
const SCREEN_HEIGHT: i32 = 480;
const DARK_GROUND: Color = Color::rgb(0x141414);

const ID_SHOP: PropertyId = PropertyId::new(1);
const ID_NPC: PropertyId = PropertyId::new(2);
const ID_INN: PropertyId = PropertyId::new(3);
const ID_QUEST: PropertyId = PropertyId::new(4);
const ID_BOARD: PropertyId = PropertyId::new(5);
const ID_CLASS: PropertyId = PropertyId::new(6);
const ID_GENDER: PropertyId = PropertyId::new(7);
const ID_GOLD: PropertyId = PropertyId::new(8);
const ID_MAP: PropertyId = PropertyId::new(9);
const ID_HAIR_STYLE: PropertyId = PropertyId::new(10);
const ID_HAIR_COLOR: PropertyId = PropertyId::new(11);
const ID_SKIN: PropertyId = PropertyId::new(12);
const ID_ARMOR: PropertyId = PropertyId::new(13);
const ID_BOOTS: PropertyId = PropertyId::new(14);
const ID_HAT: PropertyId = PropertyId::new(15);
const ID_WEAPON: PropertyId = PropertyId::new(16);
const ID_SHIELD: PropertyId = PropertyId::new(17);
const ID_INVENTORY_BASE: u32 = 100;

fn look_slot_for_id(id: PropertyId) -> Option<OutfitSlot> {
    match id {
        ID_ARMOR => Some(OutfitSlot::Armor),
        ID_BOOTS => Some(OutfitSlot::Boots),
        ID_HAT => Some(OutfitSlot::Hat),
        ID_WEAPON => Some(OutfitSlot::Weapon),
        ID_SHIELD => Some(OutfitSlot::Shield),
        _ => None,
    }
}

fn inventory_id(index: usize) -> PropertyId {
    PropertyId::new(ID_INVENTORY_BASE + index as u32)
}

/// Events from a Try It document.
#[derive(Debug, Clone)]
pub enum TryItMsg {
    Resize {
        doc: DocKey,
        width: i32,
        height: i32,
    },
    Mouse {
        doc: DocKey,
        event: MouseEvent,
    },
    Key {
        doc: DocKey,
        event: KeyEvent,
    },
    /// Tab/Shift+Tab while the game view has the keyboard focus.
    KeyFocused {
        event: KeyEvent,
    },
    /// Dragging the divider above the What Happened strip.
    LogSplit {
        doc: DocKey,
        event: MouseEvent,
    },
    Action {
        doc: DocKey,
        action: TryItAction,
    },
    ContentsActivate {
        doc: DocKey,
        id: PropertyId,
    },
    ContentsChange {
        doc: DocKey,
        id: PropertyId,
        value: PropValue,
    },
    Picked {
        doc: DocKey,
        row: usize,
    },
    PickCancelled {
        doc: DocKey,
    },
    Tick {
        doc: DocKey,
    },
}

/// Toolbar and strip actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TryItAction {
    Restart,
    OpenScreen,
    EditScreen,
    ClearLog,
    ShowAreas(bool),
    ToggleSide,
}

#[derive(Debug, Clone, Default)]
struct Selection {
    shop: Option<Key>,
    npc: Option<Key>,
    inn: Option<Key>,
    quest: Option<Key>,
    class: Option<Key>,
    map: Option<Key>,
    look: OutfitSettings,
    gold: i64,
    inventory: Vec<Option<Key>>,
    inventory_places: BTreeMap<usize, (usize, usize)>,
}

#[derive(Debug, Clone, Default)]
struct ShopLists {
    buy: Vec<GuiValue>,
    sell: Vec<GuiValue>,
    craft: Vec<GuiValue>,
}

#[derive(Debug, Clone)]
struct LastClick {
    screen: String,
    element: Option<String>,
}

#[derive(Debug, Clone)]
struct MapCache {
    key: MapCacheKey,
    pixels: Arc<Rgba8>,
}

struct ScaledCanvas {
    source: Image,
    scaled: Image,
    width: i32,
    height: i32,
}

#[derive(Debug, Clone)]
struct InventoryDrag {
    slot: usize,
    name: String,
    source: (i32, i32),
    span: (i32, i32),
}

#[derive(Debug, Clone)]
struct PlacedRow {
    slot: usize,
    name: String,
    column: i32,
    row: i32,
    columns: i32,
    rows: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MapCacheKey {
    map: Option<Key>,
    revision: u64,
    look: OutfitSettings,
}

#[derive(Debug, Clone)]
enum PickerKind {
    Row(PropertyId),
    OpenScreen,
}

/// State and widgets of one Try It document tab.
#[derive(Debug)]
pub struct TryItDoc {
    pub screen: String,
    pub width: i32,
    pub height: i32,
    pub toolbar: Handle<Panel>,
    pub restart: Handle<Button<Msg>>,
    pub open_screen: Handle<Button<Msg>>,
    pub show_areas: Handle<CheckBox<Msg>>,
    pub edit_screen: Handle<Button<Msg>>,
    pub side: Handle<GroupBox>,
    pub side_toggle: Handle<Button<Msg>>,
    pub props: Handle<PropertyGrid<Msg>>,
    pub canvas: Handle<Canvas<Msg>>,
    pub log_splitter: Handle<Canvas<Msg>>,
    pub bottom: Handle<Panel>,
    pub clear: Handle<Button<Msg>>,
    pub events: Handle<ListBox<Msg>>,
    pub picker: Handle<PickList<Msg>>,
    pub state: TryItState,
}

/// The running game and the data it was built from.
pub struct TryItState {
    pub run: GuiRun,
    selection: Selection,
    pub log: Vec<String>,
    pub show_areas: bool,
    pub map_builds: u64,
    last_click: Option<LastClick>,
    shop_lists: ShopLists,
    map_cache: Option<MapCache>,
    scaled_canvas: Option<ScaledCanvas>,
    inventory_omitted: Vec<String>,
    inventory_drag: Option<InventoryDrag>,
    side_collapsed: bool,
    side_pref: Option<bool>,
    log_height: i32,
    log_dragging: bool,
    log_drag_origin_y: i32,
    log_height_start: i32,
    zoom: i32,
    scale: f64,
    origin: Point,
    canvas_w: i32,
    canvas_h: i32,
    arrow_held: bool,
    timer: Option<TimerId>,
    project_revision: u64,
    gui_generation: u64,
    picker_kind: Option<PickerKind>,
    picker_entries: Vec<Option<Key>>,
    picker_screens: Vec<Option<String>>,
    picker_names: Vec<(String, String)>,
}

impl std::fmt::Debug for TryItState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TryItState")
            .field("open", &self.run.open_screens())
            .field("log", &self.log.len())
            .field("zoom", &self.zoom)
            .finish()
    }
}

impl TryItState {
    #[cfg(test)]
    pub fn log(&self) -> &[String] {
        &self.log
    }

    #[cfg(test)]
    pub fn zoom(&self) -> i32 {
        self.zoom
    }

    #[cfg(test)]
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// The screen and part under the last click.
    #[cfg(test)]
    pub fn last_click(&self) -> Option<(String, Option<String>)> {
        self.last_click
            .as_ref()
            .map(|click| (click.screen.clone(), click.element.clone()))
    }

    /// The client coordinates (640x480) of a canvas-local point.
    pub fn logical_point(&self, point: Point) -> Point {
        let scale = self.scale.max(0.001);
        Point::new(
            ((f64::from(point.x - self.origin.x)) / scale).floor() as i32,
            ((f64::from(point.y - self.origin.y)) / scale).floor() as i32,
        )
    }

    /// The canvas-local point of a client coordinate (640x480).
    #[cfg(test)]
    pub fn canvas_point(&self, x: i32, y: i32) -> Point {
        let scale = self.scale.max(0.001);
        let local = |value: i32| {
            let mut point = (f64::from(value) * scale).ceil() as i32;
            for _ in 0..4 {
                let mapped = (f64::from(point) / scale).floor() as i32;
                if mapped == value {
                    break;
                }
                if mapped > value {
                    point -= 1;
                } else {
                    point += 1;
                }
            }
            point
        };
        Point::new(self.origin.x + local(x), self.origin.y + local(y))
    }
}

static FONTS: OnceLock<Result<GuiFonts, String>> = OnceLock::new();

fn fonts() -> Option<&'static GuiFonts> {
    FONTS
        .get_or_init(|| GuiFonts::new(crate::fonts::FALLBACK, crate::fonts::UI_SANS))
        .as_ref()
        .ok()
}

fn push_log(state: &mut TryItState, line: String) {
    if line.trim().is_empty() {
        return;
    }
    state.log.insert(0, line);
    if state.log.len() > LOG_LIMIT {
        state.log.truncate(LOG_LIMIT);
    }
}

pub(crate) fn log_new_omitted(state: &mut TryItState, omitted: Vec<String>) {
    for name in omitted.iter().rev() {
        if !state.inventory_omitted.contains(name) {
            push_log(state, format!("Inventory Full: {name} was left out"));
        }
    }
    state.inventory_omitted = omitted;
}

fn sorted_keys(project: &Project, table: &str) -> Vec<Key> {
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    let mut keys: Vec<Key> = records.keys().cloned().collect();
    keys.sort_by(|left, right| {
        let lock = project.lock.table(table);
        let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
        let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
        lid.cmp(&rid)
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys
}

fn sorted_map_keys(project: &Project) -> Vec<Key> {
    let mut keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    keys.sort_by(|left, right| {
        let lock = project.lock.table("maps");
        let lid = lock.as_ref().and_then(|lock| lock.id_of(left));
        let rid = lock.as_ref().and_then(|lock| lock.id_of(right));
        lid.cmp(&rid)
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys
}

fn sorted_quest_keys(project: &Project) -> Vec<Key> {
    let mut keys: Vec<Key> = project
        .quests
        .keys()
        .chain(project.quest_meta.keys())
        .cloned()
        .collect();
    keys.sort_by(|left, right| {
        crate::display::quest_name(project, left)
            .to_lowercase()
            .cmp(&crate::display::quest_name(project, right).to_lowercase())
            .then_with(|| left.as_str().cmp(right.as_str()))
    });
    keys.dedup();
    keys
}

fn default_look(project: &Project) -> OutfitSettings {
    fn first_for_slot(project: &Project, slot: OutfitSlot) -> Option<Key> {
        sorted_keys(project, "items").into_iter().find(|key| {
            crate::outfit::item_matches_slot(project, slot, key)
                && resolve_item_doll(project, slot, key).is_some()
        })
    }
    OutfitSettings {
        armor: first_for_slot(project, OutfitSlot::Armor),
        boots: first_for_slot(project, OutfitSlot::Boots),
        male: Some(true),
        skin: 1,
        hair_style: 2,
        hair_color: 1,
        ..OutfitSettings::default()
    }
}

fn occupied_characters(values: &BTreeMap<String, GuiValue>) -> usize {
    values
        .iter()
        .filter(|(key, value)| key.ends_with(".occupied") && matches!(value, GuiValue::Flag(true)))
        .count()
}

fn write_character_field(
    values: &mut BTreeMap<String, GuiValue>,
    slot: usize,
    field: &str,
    value: i64,
) {
    let name = format!("menu.character_{slot}");
    if let Some(GuiValue::Map(map)) = values.get_mut(&name) {
        map.insert(format!("{name}.{field}"), GuiValue::Number(value));
    }
}

fn write_character_appearance(
    values: &mut BTreeMap<String, GuiValue>,
    slot: usize,
    appearance: Appearance,
) {
    let gender = if appearance.gender == Gender::Male {
        1
    } else {
        0
    };
    write_character_field(values, slot, "gender", gender);
    write_character_field(values, slot, "hair_style", appearance.hair_style);
    write_character_field(values, slot, "hair_color", appearance.hair_color);
    write_character_field(values, slot, "skin", appearance.skin);
}

fn write_character_equipment(
    values: &mut BTreeMap<String, GuiValue>,
    slot: usize,
    equipment: Equipment,
) {
    for (field, doll) in [
        ("armor_doll", equipment.armor),
        ("boots_doll", equipment.boots),
        ("hat_doll", equipment.hat),
        ("weapon_doll", equipment.weapon),
        ("shield_doll", equipment.shield),
    ] {
        let name = format!("menu.character_{slot}");
        if let Some(GuiValue::Map(map)) = values.get_mut(&name) {
            let key = format!("{name}.{field}");
            match doll {
                Some(doll) => {
                    map.insert(key, GuiValue::Number(doll.value));
                }
                None => {
                    map.remove(&key);
                }
            }
        }
    }
}

fn default_selection(project: &Project) -> Selection {
    let shops = sorted_keys(project, "shops");
    let npcs = sorted_keys(project, "npcs");
    let inns = sorted_keys(project, "inns");
    let classes = sorted_keys(project, "classes");
    let quests = sorted_quest_keys(project);
    let maps = sorted_map_keys(project);
    let items = sorted_keys(project, "items");
    let shop = shops.first().cloned();
    let npc = shop
        .as_ref()
        .and_then(|shop| shop_npc(project, shop))
        .or_else(|| npcs.first().cloned());
    Selection {
        shop,
        npc,
        inn: inns.first().cloned(),
        quest: quests.first().cloned(),
        class: classes.first().cloned(),
        map: maps.first().cloned(),
        look: default_look(project),
        gold: 1234,
        inventory: items
            .into_iter()
            .take(12)
            .map(Some)
            .chain(std::iter::repeat_n(None, 12))
            .take(12)
            .collect(),
        inventory_places: BTreeMap::new(),
    }
}

fn record<'a>(
    project: &'a Project,
    table: &str,
    key: &Key,
) -> Option<&'a eostudio_core::record::Record> {
    project.tables.get(table)?.get(key)
}

fn game_data(project: &Project) -> GuiData {
    let mut data = project.gui_data();
    // Several screens use the id `background`; the run engine looks up the
    // owning screen by element id, so keep those ids unique per screen without
    // touching the project data.
    for (key, screen) in data.screens.iter_mut() {
        // The player menu preset follows the pointer at screen level, which
        // would move every option away from the cursor under a mouse press.
        // The client opens it at a fixed placed point (`Ctrl_game.cpp:729-745`),
        // so keep popup menus at their placed position.
        if screen.kind == ScreenKind::Popup
            && screen
                .follow
                .as_ref()
                .is_some_and(|follow| follow.what == "pointer")
        {
            screen.follow = None;
        }
        let old = "background".to_owned();
        let new = format!("background@{key}");
        let mut renamed = false;
        for element in &mut screen.elements {
            if element.id == old {
                element.id = new.clone();
                renamed = true;
            }
        }
        if renamed {
            for element in &mut screen.elements {
                if element.parent.as_deref() == Some("background") {
                    element.parent = Some(new.clone());
                }
            }
        }
        // The shop's icon tooltip area sits over the row's icon column; the
        // original client shows the row status message for the whole row
        // (`Ctrl_shop.cpp:446-511`), including while the tip is shown.
        let list_hints: BTreeMap<String, String> = screen
            .elements
            .iter()
            .filter(|element| element.kind == gui::ElementKind::List)
            .filter_map(|element| {
                element
                    .hint
                    .as_ref()
                    .map(|hint| (element.id.clone(), hint.clone()))
            })
            .collect();
        for element in &mut screen.elements {
            if element.hint.is_none()
                && element.tooltip.is_some()
                && let Some(hint) = element
                    .parent
                    .as_deref()
                    .and_then(|parent| list_hints.get(parent))
            {
                element.hint = Some(hint.clone());
            }
        }
    }
    data
}

fn original_element_id(screen: &str, id: &str) -> String {
    let suffix = format!("@{screen}");
    id.strip_suffix(&suffix).unwrap_or(id).to_owned()
}

fn int_value(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Int(number)) => Some(*number),
        Some(Value::Enum(name)) => name.trim().parse().ok(),
        Some(Value::Bool(flag)) => Some(i64::from(*flag)),
        _ => None,
    }
}

fn record_int(record: &eostudio_core::record::Record, field: &str) -> i64 {
    int_value(record.get(field)).unwrap_or(0)
}

fn ref_key(project: &Project, table: &str, value: Option<&Value>) -> Option<Key> {
    match value {
        Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
        Some(Value::Ref(RefValue::None)) => None,
        Some(Value::Ref(RefValue::Dangling(_))) => None,
        Some(Value::Int(0)) | None => None,
        Some(Value::Int(id)) => {
            let id = u32::try_from(*id).ok()?;
            let lock = project.lock.table(table)?;
            lock.key_of(id).cloned()
        }
        Some(Value::Str(key)) => Key::new(key.clone()).ok(),
        _ => None,
    }
}

fn enum_as_int(project: &Project, table: &str, enum_name: &str, value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Enum(name)) => project
            .schema(table)
            .and_then(|schema| schema.enum_def(enum_name))
            .and_then(|def| def.value(name))
            .unwrap_or(0),
        Some(other) => int_value(Some(other))
            .or_else(|| match other {
                Value::Str(text) => text.trim().parse().ok(),
                _ => None,
            })
            .unwrap_or(0),
        None => 0,
    }
}

/// The NPC that hosts a shop or inn when both records are present.
fn shop_npc(project: &Project, shop_key: &Key) -> Option<Key> {
    let shop = record(project, "shops", shop_key)?;
    let behavior = record_int(shop, "behavior_id");
    if behavior == 0 {
        return None;
    }
    let npcs = project.tables.get("npcs")?;
    for (key, npc) in npcs {
        let type_value = enum_as_int(project, "npcs", "NpcType", npc.get("type"));
        let npc_behavior = record_int(npc, "behavior_id");
        if type_value == 6 && npc_behavior == behavior {
            return Some(key.clone());
        }
    }
    None
}

#[derive(Debug, Clone)]
struct ItemInfo {
    key: Key,
    name: String,
    graphic: i64,
    type_value: i64,
    gender: bool,
    weight: i64,
    size: u8,
}

fn item_info(project: &Project, key: &Key) -> Option<ItemInfo> {
    let record = record(project, "items", key)?;
    let name = crate::display::record_name(project, "items", key);
    let graphic = record
        .get("graphic_id")
        .and_then(|value| int_value(Some(value)))
        .unwrap_or(1);
    let type_value = enum_as_int(project, "items", "ItemType", record.get("type"));
    let gender = record_int(record, "spec2") != 0;
    let weight = record_int(record, "weight");
    let size = crate::editor::preview::item_size_value(project, record);
    Some(ItemInfo {
        key: key.clone(),
        name,
        graphic,
        type_value,
        gender,
        weight,
        size,
    })
}

fn item_entry_map(info: &ItemInfo, price: i64, max_amount: i64) -> GuiValue {
    let mut map = BTreeMap::new();
    map.insert(
        "_item.key".to_owned(),
        GuiValue::Text(info.key.as_str().to_owned()),
    );
    map.insert("item.name".to_owned(), GuiValue::Text(info.name.clone()));
    map.insert(
        "item.icon".to_owned(),
        GuiValue::Number(info.graphic.max(1)),
    );
    map.insert("item.price".to_owned(), GuiValue::Number(price));
    map.insert("item.max_amount".to_owned(), GuiValue::Number(max_amount));
    map.insert("item.gender".to_owned(), GuiValue::Flag(info.gender));
    map.insert("item.type".to_owned(), GuiValue::Number(info.type_value));
    map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
    map.insert("item.highlight".to_owned(), GuiValue::Flag(false));
    map.insert("item.selected".to_owned(), GuiValue::Flag(false));
    GuiValue::Map(map)
}

fn shop_lists(project: &Project, shop_key: Option<&Key>) -> ShopLists {
    let Some(shop_key) = shop_key else {
        return ShopLists::default();
    };
    let Some(shop) = record(project, "shops", shop_key) else {
        return ShopLists::default();
    };
    let mut buy = Vec::new();
    let mut sell = Vec::new();
    let mut craft = Vec::new();
    if let Some(Value::List(trades)) = shop.get("trades") {
        for trade in trades {
            let Value::Struct(row) = trade else {
                continue;
            };
            let Some(item_key) = ref_key(project, "items", row.get("item_id")) else {
                continue;
            };
            let Some(info) = item_info(project, &item_key) else {
                continue;
            };
            let buy_price = record_int(row, "buy_price");
            let sell_price = record_int(row, "sell_price");
            let max_amount = record_int(row, "max_amount");
            if buy_price > 0 {
                buy.push(item_entry_map(&info, buy_price, max_amount));
            }
            if sell_price > 0 {
                sell.push(item_entry_map(&info, sell_price, max_amount));
            }
        }
    }
    if let Some(Value::List(crafts)) = shop.get("crafts") {
        for recipe in crafts {
            let Value::Struct(row) = recipe else {
                continue;
            };
            let Some(item_key) = ref_key(project, "items", row.get("item_id")) else {
                continue;
            };
            let Some(info) = item_info(project, &item_key) else {
                continue;
            };
            let count = match row.get("ingredients") {
                Some(Value::List(items)) => items
                    .iter()
                    .filter(|ingredient| {
                        matches!(ingredient, Value::Struct(row) if record_int(row, "amount") > 0)
                    })
                    .count() as i64,
                _ => 0,
            };
            craft.push(item_entry_map(&info, count, 0));
        }
    }
    ShopLists { buy, sell, craft }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct InventoryLayout {
    pub(crate) rows: Vec<GuiValue>,
    pub(crate) omitted: Vec<String>,
    pub(crate) weight: i64,
}

fn inventory_grid_size(data: &GuiData) -> (usize, usize) {
    data.screens
        .get("panel-inventory")
        .and_then(|screen| screen.elements.iter().find(|element| element.id == "grid"))
        .map(|grid| {
            (
                grid.columns.unwrap_or(17).max(1) as usize,
                grid.rows.unwrap_or(4).max(1) as usize,
            )
        })
        .unwrap_or((17, 4))
}

pub(crate) fn inventory_rows(
    project: &Project,
    keys: &[Option<Key>],
    columns: usize,
    rows: usize,
    places: &BTreeMap<usize, (usize, usize)>,
) -> InventoryLayout {
    let mut occupied = vec![vec![false; columns]; rows];
    let mut pending = Vec::new();
    for (slot, key) in keys.iter().enumerate() {
        let Some(key) = key else {
            continue;
        };
        let Some(info) = item_info(project, key) else {
            continue;
        };
        let (span_cols, span_rows) = eostudio_core::gfx_ids::item_grid_span(info.size);
        pending.push((slot, info, span_cols as usize, span_rows as usize));
    }
    let mut placed: Vec<(usize, BTreeMap<String, GuiValue>)> = Vec::new();
    let mut placed_flags = vec![false; pending.len()];
    // Restore the positions the user already arranged first, then fill free places in order.
    for (index, (slot, info, span_cols, span_rows)) in pending.iter().enumerate() {
        let Some(&(column, row)) = places.get(slot) else {
            continue;
        };
        if column + span_cols > columns
            || row + span_rows > rows
            || (row..row + span_rows).any(|r| (column..column + span_cols).any(|c| occupied[r][c]))
        {
            continue;
        }
        for row_slice in &mut occupied[row..row + span_rows] {
            for cell in &mut row_slice[column..column + span_cols] {
                *cell = true;
            }
        }
        placed.push((
            *slot,
            inventory_row_map(info, *slot, column, row, *span_cols, *span_rows),
        ));
        placed_flags[index] = true;
    }
    let mut omitted = Vec::new();
    for (index, (slot, info, span_cols, span_rows)) in pending.iter().enumerate() {
        if placed_flags[index] {
            continue;
        }
        let Some((column, row)) = place_item(&occupied, columns, rows, *span_cols, *span_rows)
        else {
            omitted.push(info.name.clone());
            continue;
        };
        for row_slice in &mut occupied[row..row + span_rows] {
            for cell in &mut row_slice[column..column + span_cols] {
                *cell = true;
            }
        }
        placed.push((
            *slot,
            inventory_row_map(info, *slot, column, row, *span_cols, *span_rows),
        ));
    }
    placed.sort_by_key(|(slot, _)| *slot);
    let weight = placed
        .iter()
        .filter_map(|(_, map)| map.get("item.weight").and_then(GuiValue::as_number))
        .sum();
    InventoryLayout {
        rows: placed
            .into_iter()
            .map(|(_, map)| GuiValue::Map(map))
            .collect(),
        omitted,
        weight,
    }
}

fn inventory_row_map(
    info: &ItemInfo,
    slot: usize,
    column: usize,
    row: usize,
    span_cols: usize,
    span_rows: usize,
) -> BTreeMap<String, GuiValue> {
    let mut map = BTreeMap::new();
    map.insert(
        "_item.key".to_owned(),
        GuiValue::Text(info.key.as_str().to_owned()),
    );
    map.insert("item.name".to_owned(), GuiValue::Text(info.name.clone()));
    map.insert(
        "item.icon".to_owned(),
        GuiValue::Number(info.graphic.max(1)),
    );
    map.insert("item.amount".to_owned(), GuiValue::Number(1));
    map.insert(
        "item.size".to_owned(),
        GuiValue::Number(i64::from(info.size)),
    );
    map.insert("item.weight".to_owned(), GuiValue::Number(info.weight));
    map.insert("item.column".to_owned(), GuiValue::Number(column as i64));
    map.insert("item.row".to_owned(), GuiValue::Number(row as i64));
    map.insert(
        "item.columns".to_owned(),
        GuiValue::Number(span_cols as i64),
    );
    map.insert("item.rows".to_owned(), GuiValue::Number(span_rows as i64));
    map.insert("item.visible".to_owned(), GuiValue::Flag(true));
    map.insert("item.type".to_owned(), GuiValue::Number(info.type_value));
    map.insert("item.gender".to_owned(), GuiValue::Flag(info.gender));
    map.insert("item.blocked".to_owned(), GuiValue::Flag(false));
    map.insert(
        "item.inventory_slot".to_owned(),
        GuiValue::Number(slot as i64),
    );
    map
}

fn place_item(
    occupied: &[Vec<bool>],
    cols: usize,
    rows: usize,
    span_cols: usize,
    span_rows: usize,
) -> Option<(usize, usize)> {
    if span_cols == 0 || span_rows == 0 || span_cols > cols || span_rows > rows {
        return None;
    }
    for row in 0..=rows - span_rows {
        for column in 0..=cols - span_cols {
            let free = (row..row + span_rows)
                .all(|r| (column..column + span_cols).all(|c| !occupied[r][c]));
            if free {
                return Some((column, row));
            }
        }
    }
    None
}

fn quest_lines(project: &Project, key: Option<&Key>) -> Vec<GuiValue> {
    let Some(key) = key else {
        return Vec::new();
    };
    let name = crate::display::quest_name(project, key);
    let mut map = BTreeMap::new();
    map.insert("item.name".to_owned(), GuiValue::Text(name));
    map.insert(
        "item.detail".to_owned(),
        GuiValue::Text("In progress".to_owned()),
    );
    map.insert("item.progress".to_owned(), GuiValue::Text("n/a".to_owned()));
    map.insert("item.step_icon".to_owned(), GuiValue::Number(0));
    map.insert("item.hovered".to_owned(), GuiValue::Flag(false));
    vec![GuiValue::Map(map)]
}

fn inn_questions(project: &Project, key: Option<&Key>) -> Vec<GuiValue> {
    let Some(key) = key else {
        return Vec::new();
    };
    let Some(inn) = record(project, "inns", key) else {
        return Vec::new();
    };
    let Some(Value::List(questions)) = inn.get("questions") else {
        return Vec::new();
    };
    questions
        .iter()
        .filter_map(|question| {
            let Value::Struct(row) = question else {
                return None;
            };
            let text = match row.get("question") {
                Some(Value::Str(text)) => text.clone(),
                _ => return None,
            };
            let mut map = BTreeMap::new();
            map.insert("item.text".to_owned(), GuiValue::Text(text));
            Some(GuiValue::Map(map))
        })
        .collect()
}

fn set_value(contents: &mut Contents, key: &str, value: GuiValue) {
    contents.set(key, value);
}

fn class_max_weight(project: &Project, class_key: Option<&Key>) -> Option<i64> {
    let key = class_key?;
    let character = eostudio_core::combat::Character::from_project(
        &project.formulas,
        project,
        key,
        1,
        eostudio_core::combat::Stats::default(),
        &[],
    )
    .ok()?;
    Some(i64::from(character.max_weight))
}

fn start_inventory_drag(run: &mut GuiRun, entry: usize) -> Option<InventoryDrag> {
    let row = match run.value("inventory.items") {
        Some(GuiValue::List(rows)) => match rows.get(entry) {
            Some(GuiValue::Map(map)) => map.clone(),
            _ => return None,
        },
        _ => return None,
    };
    let number = |key: &str| row.get(key).and_then(GuiValue::as_number).unwrap_or(0);
    let text = |key: &str| match row.get(key) {
        Some(GuiValue::Text(text)) => text.clone(),
        _ => String::new(),
    };
    let slot = usize::try_from(number("item.inventory_slot")).ok()?;
    let size = u8::try_from(number("item.size").clamp(0, 7)).ok()?;
    let (cols, rows) = eostudio_core::gfx_ids::item_grid_span(size);
    let icon = number("item.icon").max(1);
    let extra_cols = i64::from(cols.saturating_sub(1));
    let half_width = if extra_cols > 0 { 24 } else { 12 };
    let half_height = if size <= 3 {
        12 * i64::from(size) + 12
    } else {
        12 * i64::from(size) - 36
    };
    run.set_value("inventory.tooltip_visible", GuiValue::Flag(false));
    run.set_value("inventory.dragging", GuiValue::Flag(true));
    run.set_value("inventory.drag_icon", GuiValue::Number(icon));
    run.set_value("drag.item_offset_x", GuiValue::Number(-half_width));
    run.set_value("drag.item_offset_y", GuiValue::Number(-half_height));
    Some(InventoryDrag {
        slot,
        name: text("item.name"),
        source: (number("item.column") as i32, number("item.row") as i32),
        span: (i32::from(cols), i32::from(rows)),
    })
}

fn placed_rows(run: &GuiRun) -> Vec<PlacedRow> {
    let Some(GuiValue::List(rows)) = run.value("inventory.items") else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let GuiValue::Map(map) = row else {
                return None;
            };
            let number = |key: &str| map.get(key).and_then(GuiValue::as_number).unwrap_or(0);
            let slot = usize::try_from(number("item.inventory_slot")).ok()?;
            let name = match map.get("item.name") {
                Some(GuiValue::Text(text)) => text.clone(),
                _ => String::new(),
            };
            Some(PlacedRow {
                slot,
                name,
                column: number("item.column") as i32,
                row: number("item.row") as i32,
                columns: number("item.columns").max(1) as i32,
                rows: number("item.rows").max(1) as i32,
            })
        })
        .collect()
}

fn rectangles_overlap(left: (i32, i32, i32, i32), right: (i32, i32, i32, i32)) -> bool {
    let (lx, ly, lw, lh) = left;
    let (rx, ry, rw, rh) = right;
    lx < rx + rw && lx + lw > rx && ly < ry + rh && ly + lh > ry
}

fn finish_inventory_drag(
    doc: &mut TryItDoc,
    data: &GuiData,
    x: i32,
    y: i32,
) -> (bool, Option<String>) {
    let Some(drag) = doc.state.inventory_drag.take() else {
        return (false, None);
    };
    doc.state
        .run
        .set_value("inventory.dragging", GuiValue::Flag(false));
    doc.state
        .run
        .set_value("inventory.highlights", GuiValue::List(Vec::new()));
    doc.state
        .run
        .set_value("inventory.tooltip_visible", GuiValue::Flag(false));
    let put_back = |drag: &InventoryDrag| Some(format!("Put Item Back: {}", drag.name));
    let Some(screen) = data.screens.get("panel-inventory") else {
        return (false, put_back(&drag));
    };
    let Some(grid) = screen.elements.iter().find(|element| element.id == "grid") else {
        return (false, put_back(&drag));
    };
    let Some(place) = doc.state.run.screen_place("panel-inventory") else {
        return (false, put_back(&drag));
    };
    let hit = grid.hit.unwrap_or(grid.rect);
    let (hit_x, hit_y) = (place[0] + hit[0], place[1] + hit[1]);
    if x < hit_x || y < hit_y || x >= hit_x + hit[2] || y >= hit_y + hit[3] {
        return (false, put_back(&drag));
    }
    let cell = grid.cell.unwrap_or([26, 26]);
    if cell[0] <= 0 || cell[1] <= 0 {
        return (false, put_back(&drag));
    }
    let columns = grid.columns.unwrap_or(17).max(1);
    let rows = grid.rows.unwrap_or(4).max(1);
    let grid_x = place[0] + grid.rect[0];
    let grid_y = place[1] + grid.rect[1];
    let extra_cols = drag.span.0 - 1;
    let extra_rows = drag.span.1 - 1;
    let x_offset = 12 * i64::from(extra_cols > 0);
    let y_offset = 12 * i64::from(extra_rows);
    let mut column = ((i64::from(x) - i64::from(grid_x) - x_offset) / i64::from(cell[0])) as i32;
    let mut row = ((i64::from(y) - i64::from(grid_y) - y_offset) / i64::from(cell[1])) as i32;
    column = column.clamp(0, (columns - 1 - extra_cols).max(0));
    row = row.clamp(0, (rows - 1 - extra_rows).max(0));
    if (column, row) == drag.source {
        return (false, Some(format!("Picked Up Item: {}", drag.name)));
    }
    let placed = placed_rows(&doc.state.run);
    let overlaps: Vec<&PlacedRow> = placed
        .iter()
        .filter(|item| {
            item.slot != drag.slot
                && rectangles_overlap(
                    (column, row, drag.span.0, drag.span.1),
                    (item.column, item.row, item.columns, item.rows),
                )
        })
        .collect();
    let mut places: BTreeMap<usize, (usize, usize)> = placed
        .iter()
        .map(|item| {
            (
                item.slot,
                (item.column.max(0) as usize, item.row.max(0) as usize),
            )
        })
        .collect();
    match overlaps.as_slice() {
        [] => {
            places.insert(drag.slot, (column as usize, row as usize));
            doc.state.selection.inventory_places = places;
            (true, Some(format!("Moved Item: {}", drag.name)))
        }
        [other] => {
            let source_column = drag.source.0;
            let source_row = drag.source.1;
            let third_overlap = placed.iter().any(|item| {
                item.slot != drag.slot
                    && item.slot != other.slot
                    && rectangles_overlap(
                        (source_column, source_row, other.columns, other.rows),
                        (item.column, item.row, item.columns, item.rows),
                    )
            });
            if source_column + other.columns <= columns
                && source_row + other.rows <= rows
                && !third_overlap
            {
                places.insert(drag.slot, (column as usize, row as usize));
                places.insert(other.slot, (source_column as usize, source_row as usize));
                doc.state.selection.inventory_places = places;
                (
                    true,
                    Some(format!("Swapped Item: {} and {}", drag.name, other.name)),
                )
            } else {
                (false, Some(format!("Could Not Move Item: {}", drag.name)))
            }
        }
        _ => (false, Some(format!("Could Not Move Item: {}", drag.name))),
    }
}

/// Text boxes start empty in Try It; the sample strings are for the screen
/// editor previews only. The amount box is the exception because the client
/// fills it with "1" and puts the slider at the start when it opens.
fn clear_sample_text_boxes(data: &GuiData, state: &mut GuiState) {
    let mut keys = BTreeSet::new();
    for screen in data.screens.values() {
        for element in &screen.elements {
            if element.kind == gui::ElementKind::Edit
                && let Some(key) = &element.value
            {
                keys.insert(key.clone());
            }
        }
    }
    for key in &keys {
        let value = if key == "game.amount_text" { "1" } else { "" };
        state
            .values
            .insert(key.clone(), GuiValue::Text(value.to_owned()));
    }
    if keys.contains("game.amount_text") && state.values.contains_key("game.amount_slider_offset") {
        state
            .values
            .insert("game.amount_slider_offset".to_owned(), GuiValue::Number(0));
    }
}

fn build_contents(
    project: &Project,
    data: &GuiData,
    selection: &Selection,
    target: &str,
) -> (Contents, ShopLists, Vec<String>) {
    let mut state = GuiState::new(data);
    let texts = render::gui_texts(project, data);
    render::fill_samples(&mut state, data, project, false, false, &texts);
    clear_sample_text_boxes(data, &mut state);
    if target == "character-select"
        && let Some(preview) = data.screens.get(target).and_then(|screen| {
            screen
                .previews
                .iter()
                .max_by_key(|preview| occupied_characters(&preview.values))
        })
    {
        for (key, value) in &preview.values {
            state.values.insert(key.clone(), value.clone());
        }
    }
    let mut contents = Contents::samples(data);
    contents.values = state.values.clone();
    contents.texts = texts;

    // Shop and shop NPC.
    let lists = shop_lists(project, selection.shop.as_ref());
    set_value(
        &mut contents,
        "shop.buy_count",
        GuiValue::Number(lists.buy.len() as i64),
    );
    set_value(
        &mut contents,
        "shop.sell_count",
        GuiValue::Number(lists.sell.len() as i64),
    );
    set_value(
        &mut contents,
        "shop.craft_count",
        GuiValue::Number(lists.craft.len() as i64),
    );
    set_value(
        &mut contents,
        "shop.has_craft_items",
        GuiValue::Flag(!lists.craft.is_empty()),
    );
    let npc_name = selection
        .npc
        .as_ref()
        .map(|key| crate::display::record_name(project, "npcs", key))
        .or_else(|| {
            selection
                .shop
                .as_ref()
                .and_then(|shop| shop_npc(project, shop))
                .map(|npc| crate::display::record_name(project, "npcs", &npc))
        })
        .unwrap_or_else(|| "Shop Keeper".to_owned());
    set_value(
        &mut contents,
        "shop.npc_name",
        GuiValue::Text(npc_name.clone()),
    );
    set_value(&mut contents, "inn.npc_name", GuiValue::Text(npc_name));
    set_value(
        &mut contents,
        "shop.items",
        GuiValue::List(lists.buy.clone()),
    );
    set_value(
        &mut contents,
        "shop.page",
        GuiValue::Text("menu".to_owned()),
    );
    set_value(&mut contents, "shop.thumb_offset", GuiValue::Number(0));

    // Inn questions.
    let questions = inn_questions(project, selection.inn.as_ref());
    if !questions.is_empty() {
        set_value(&mut contents, "inn.questions", GuiValue::List(questions));
    }

    // Inventory, gold and status.
    let (grid_columns, grid_rows) = inventory_grid_size(data);
    let inventory = inventory_rows(
        project,
        &selection.inventory,
        grid_columns,
        grid_rows,
        &selection.inventory_places,
    );
    set_value(
        &mut contents,
        "inventory.items",
        GuiValue::List(inventory.rows),
    );
    set_value(
        &mut contents,
        "inventory.highlights",
        GuiValue::List(Vec::new()),
    );
    set_value(
        &mut contents,
        "inventory.tooltip_visible",
        GuiValue::Flag(false),
    );
    set_value(&mut contents, "inventory.dragging", GuiValue::Flag(false));
    set_value(
        &mut contents,
        "status.gold",
        GuiValue::Number(selection.gold),
    );
    let carried_weight = inventory.weight;
    let sample_max = data
        .values
        .get("status.max_weight")
        .and_then(|def| def.sample.as_ref())
        .and_then(GuiValue::as_number)
        .unwrap_or(100);
    let max_weight = class_max_weight(project, selection.class.as_ref()).unwrap_or(sample_max);
    set_value(
        &mut contents,
        "status.weight",
        GuiValue::Number(carried_weight),
    );
    set_value(
        &mut contents,
        "status.max_weight",
        GuiValue::Number(max_weight),
    );
    if project.manifest.preset.starts_with("0.3") && data.values.contains_key("main.clock_text") {
        set_value(
            &mut contents,
            "main.clock_text",
            GuiValue::Text(format!("{carried_weight} / {max_weight} w")),
        );
    }
    set_value(&mut contents, "bank.gold", GuiValue::Number(selection.gold));
    let gold_name = project
        .tables
        .get("items")
        .and_then(|records| {
            records.iter().find_map(|(key, record)| {
                let name = crate::display::record_name(project, "items", key);
                if name.eq_ignore_ascii_case("gold") {
                    Some(name.to_lowercase())
                } else {
                    let _ = record;
                    None
                }
            })
        })
        .unwrap_or_else(|| "gold".to_owned());
    for key in [
        "bank.gold_name",
        "barber.gold_name",
        "jukebox.gold_name",
        "message.gold_name",
    ] {
        set_value(&mut contents, key, GuiValue::Text(gold_name.clone()));
    }

    // Class and look.
    let class_name = selection
        .class
        .as_ref()
        .map(|key| crate::display::record_name(project, "classes", key))
        .unwrap_or_else(|| "Novice".to_owned());
    set_value(
        &mut contents,
        "paperdoll.class_name",
        GuiValue::Text(class_name.clone()),
    );
    set_value(
        &mut contents,
        "message.class_name",
        GuiValue::Text(class_name.clone()),
    );
    set_value(
        &mut contents,
        "book.class_name",
        GuiValue::Text(class_name.clone()),
    );
    let appearance = selection.look.appearance(Gender::Female);
    set_value(
        &mut contents,
        "menu.preview.gender",
        GuiValue::Number(i64::from(appearance.gender == Gender::Male)),
    );
    set_value(
        &mut contents,
        "menu.preview.hair_style",
        GuiValue::Number(appearance.hair_style),
    );
    set_value(
        &mut contents,
        "menu.preview.hair_color",
        GuiValue::Number(appearance.hair_color),
    );
    set_value(
        &mut contents,
        "menu.preview.skin",
        GuiValue::Number(appearance.skin),
    );
    if target == "character-select" {
        let outfit = selection.look.equipment(project, None);
        let plain = default_look(project).equipment(project, None);
        write_character_appearance(&mut contents.values, 1, appearance);
        write_character_equipment(&mut contents.values, 1, outfit);
        write_character_equipment(&mut contents.values, 2, plain);
        write_character_equipment(&mut contents.values, 3, plain);
    }
    for (slot, key_name) in [
        (OutfitSlot::Armor, "paperdoll.armor_graphic"),
        (OutfitSlot::Boots, "paperdoll.boots_graphic"),
        (OutfitSlot::Hat, "paperdoll.head_graphic"),
        (OutfitSlot::Weapon, "paperdoll.weapon_graphic"),
        (OutfitSlot::Shield, "paperdoll.shield_graphic"),
    ] {
        let graphic = selection
            .look
            .key(slot)
            .and_then(|key| item_info(project, key))
            .map_or(0, |info| info.graphic.max(0));
        set_value(&mut contents, key_name, GuiValue::Number(graphic));
    }

    // Quest lines.
    let lines = quest_lines(project, selection.quest.as_ref());
    if !lines.is_empty() {
        set_value(&mut contents, "quest.lines", GuiValue::List(lines));
    }

    // The map is drawn by the app; keep the map name out of raw values.
    let _ = data;

    (contents, lists, inventory.omitted)
}

fn screens_behind(data: &GuiData, target: &str) -> Vec<String> {
    let play = || {
        ["main", "hud", "bottom-hud", "panel-chat", "drag"]
            .into_iter()
            .filter(|key| data.screens.contains_key(*key))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let mut out: Vec<String> = match target {
        "main" => play(),
        "main-menu" | "character-select" | "create-account" | "login" | "intro" | "credits"
        | "account-name-grid" | "password-grid" | "password-reset" | "signup-code" => Vec::new(),
        "change-password" | "create-character" => {
            vec!["character-select".to_owned()]
        }
        "menu-message-box" | "menu-text-window" => vec!["main-menu".to_owned()],
        "inventory-tooltip" => {
            vec![
                "main".to_owned(),
                "hud".to_owned(),
                "bottom-hud".to_owned(),
                "panel-inventory".to_owned(),
                "drag".to_owned(),
            ]
        }
        _ => {
            if data
                .screens
                .get(target)
                .is_some_and(|screen| screen.kind == ScreenKind::Screen)
            {
                Vec::new()
            } else if target.starts_with("menu-") {
                vec!["main-menu".to_owned()]
            } else {
                let mut base = play();
                if target != "panel-chat"
                    && data
                        .screens
                        .get(target)
                        .is_some_and(|screen| screen.kind == ScreenKind::Panel)
                {
                    base.retain(|key| key != "panel-chat");
                }
                base
            }
        }
    };
    out.retain(|key| data.screens.contains_key(key) && key != target);
    if data.screens.contains_key(target) {
        out.push(target.to_owned());
    }
    out
}

struct Preserve {
    open: Vec<String>,
    values: BTreeMap<String, GuiValue>,
    places: BTreeMap<String, [i32; 2]>,
    focus: Option<String>,
}

fn preserve_from_run(run: &GuiRun, data: &GuiData) -> Preserve {
    let mut values = BTreeMap::new();
    let mut places = BTreeMap::new();
    for screen in run.open_screens() {
        if !data.screens.contains_key(screen) {
            continue;
        }
        for suffix in ["page", "scroll"] {
            let key = format!("{screen}.{suffix}");
            if let Some(value) = run.value(&key) {
                values.insert(key, value.clone());
            }
        }
        if let Some(place) = run.screen_place(screen)
            && let Some(defined) = data.screens.get(screen)
            && place != [defined.rect[0], defined.rect[1]]
        {
            places.insert(screen.clone(), place);
        }
    }
    Preserve {
        open: run
            .open_screens()
            .iter()
            .filter(|key| data.screens.contains_key(*key))
            .cloned()
            .collect(),
        values,
        places,
        focus: run.focused().map(str::to_owned),
    }
}

fn make_run(
    project: &Project,
    data: &GuiData,
    selection: &Selection,
    target: &str,
    preserve: Option<&Preserve>,
) -> (GuiRun, ShopLists, Vec<String>) {
    let (mut contents, lists, omitted) = build_contents(project, data, selection, target);
    if let Some(preserve) = preserve {
        if !preserve.open.is_empty() {
            contents.open = preserve.open.clone();
        } else {
            contents.open = screens_behind(data, target);
        }
        for (key, value) in &preserve.values {
            contents.values.insert(key.clone(), value.clone());
        }
        contents.places = preserve.places.clone();
        contents.focus = preserve.focus.clone();
    } else {
        contents.open = screens_behind(data, target);
    }
    let mut run = GuiRun::new(data, contents);
    sync_page_lists(&mut run, &lists);
    (run, lists, omitted)
}

fn sync_page_lists(run: &mut GuiRun, lists: &ShopLists) {
    let page = run
        .value("shop.page")
        .and_then(GuiValue::as_text)
        .unwrap_or("")
        .to_owned();
    let items = match page.as_str() {
        "buy" => lists.buy.clone(),
        "sell" => lists.sell.clone(),
        "craft" => lists.craft.clone(),
        _ => lists.buy.clone(),
    };
    run.set_value("shop.items", GuiValue::List(items));
}

fn screen_name(data: &GuiData, key: &str) -> String {
    data.screens
        .get(key)
        .map(|screen| screen.name.clone())
        .unwrap_or_else(|| crate::display::humanize_slug(key))
}

fn action_name(data: &GuiData, key: &str) -> String {
    data.actions
        .get(key)
        .map(|action| action.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::display::humanize_slug(key))
}

fn sound_name(data: &GuiData, key: &str) -> String {
    data.sounds
        .get(key)
        .map(|sound| sound.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| crate::display::humanize_slug(key))
}

fn action_has_effects(key: &str) -> bool {
    static EFFECT_ACTIONS: OnceLock<BTreeSet<String>> = OnceLock::new();
    EFFECT_ACTIONS
        .get_or_init(|| {
            eostudio_core::gui::run::builtin_effect_files()
                .map(|files| files.into_iter().map(|(action, _)| action).collect())
                .unwrap_or_default()
        })
        .contains(key)
}

fn list_entry_name(run: &GuiRun, source: &str, entry: usize) -> Option<String> {
    let GuiValue::List(rows) = run.value(source)? else {
        return None;
    };
    let GuiValue::Map(map) = rows.get(entry)? else {
        return None;
    };
    match map.get("item.name").or_else(|| map.get("name")) {
        Some(GuiValue::Text(name)) => Some(name.clone()),
        _ => None,
    }
}

const SPECIAL_PAST_TENSE: &[(&str, &str)] = &[
    ("boss.bars", "Scanned boss bars"),
    ("settings.toggle-log", "Toggled chat log"),
    ("menu.credits", "Opened credits"),
    ("inventory.drop-button", "Clicked drop item button"),
    ("inventory.junk-button", "Clicked junk item button"),
    ("inventory.grid-click", "Picked up or placed item"),
    ("inventory.use-item", "Used or equipped item"),
    ("skills.grid-click", "Picked or placed skill"),
    ("spells.grid-click", "Selected or placed spell"),
    ("player-menu.friend", "Added or removed a friend"),
    ("social.toggle-friend", "Removed or added a friend"),
    ("player-menu.ignore", "Added or removed an ignored player"),
    ("social.toggle-ignore", "Ignored or unignored a name"),
    ("dialog.toggle-quest-list", "Showed or hid the quest list"),
    ("menu.preview-toggle", "Showed or hid preview hair"),
    ("message-board.close", "Closed or left the message board"),
    (
        "menu.password-reset-at-sign",
        "Pressed at sign on password reset",
    ),
    ("ui.escape", "Pressed Escape"),
    ("settings.open-help", "Clicked game help button"),
    ("notification.toggle", "Changed notification rule"),
    ("settings.next-keyboard", "Switched keyboard layout"),
    ("menu.password-grid-info", "Opened keypad help"),
    ("settings.next-language", "Switched language"),
    ("settings.toggle-music", "Toggled music"),
    ("menu.new-character", "Started new character"),
    ("menu.hair-page-next", "Went to the next hair page"),
    ("dialog.next", "Went to the next dialog page"),
    ("barber.next-page", "Went to the next style page"),
    ("ui.panel-click-gate", "Clicked panel button"),
    ("settings.toggle-requests", "Switched player requests"),
    ("menu.hair-page-prev", "Went to the previous hair page"),
    ("dialog.previous", "Went to the previous dialog page"),
    ("barber.previous-page", "Went to the previous style page"),
    (
        "settings.toggle-private-messages",
        "Toggled private messages",
    ),
    ("inventory.right-click-grid", "Right-clicked inventory item"),
    (
        "ui.screenshot-print-screen",
        "Took screenshot with Print Screen",
    ),
    (
        "ui.screenshot-scroll-lock",
        "Took screenshot with Scroll Lock",
    ),
    ("settings.toggle-shadows", "Toggled shadows"),
    ("settings.toggle-sound", "Toggled sound"),
    ("settings.toggle-balloons", "Toggled speech balloons"),
    ("settings.cycle-filter", "Switched word filter"),
];

fn past_tense_action(action: &str, name: &str) -> Option<String> {
    if let Some((_, line)) = SPECIAL_PAST_TENSE
        .iter()
        .find(|(special, _)| *special == action)
    {
        return Some((*line).to_owned());
    }
    let mut parts = name.splitn(2, ' ');
    let first = parts.next().unwrap_or("");
    let rest = parts.next();
    let past = match first {
        "Accept" => "Accepted",
        "Acknowledge" => "Acknowledged",
        "Add" => "Added",
        "Address" => "Addressed",
        "Agree" => "Agreed",
        "Ask" => "Asked",
        "Assign" => "Assigned",
        "Back" => "Went back",
        "Buy" => "Bought",
        "Cancel" => "Canceled",
        "Cast" => "Cast",
        "Change" => "Changed",
        "Choose" => "Chose",
        "Clear" => "Cleared",
        "Click" => "Clicked",
        "Close" => "Closed",
        "Confirm" => "Confirmed",
        "Continue" => "Continued",
        "Craft" => "Crafted",
        "Create" => "Created",
        "Cycle" => "Cycled",
        "Delete" => "Deleted",
        "Deposit" => "Deposited",
        "Destroy" => "Destroyed",
        "Disband" => "Disbanded",
        "Do" => "Did",
        "Drag" => "Dragged",
        "Drop" => "Dropped",
        "Enable" => "Enabled",
        "Enter" => "Entered",
        "Equip" => "Equipped",
        "Exit" => "Exited",
        "Finish" => "Finished",
        "Follow" => "Followed",
        "Forget" => "Forgot",
        "Give" => "Gave",
        "Ignore" => "Ignored",
        "Invite" => "Invited",
        "Join" => "Joined",
        "Junk" => "Junked",
        "Leave" => "Left",
        "Load" => "Loaded",
        "Log" => "Logged",
        "Look" => "Looked",
        "Message" => "Messaged",
        "Move" => "Moved",
        "Open" => "Opened",
        "Pick" => "Picked",
        "Play" => "Played",
        "Put" => "Put",
        "Recover" => "Recovered",
        "Register" => "Registered",
        "Remove" => "Removed",
        "Report" => "Reported",
        "Request" => "Requested",
        "Reset" => "Reset",
        "Scroll" => "Scrolled",
        "Select" => "Selected",
        "Sell" => "Sold",
        "Send" => "Sent",
        "Set" => "Set",
        "Show" => "Showed",
        "Step" => "Stepped",
        "Store" => "Stored",
        "Submit" => "Submitted",
        "Switch" => "Switched",
        "Take" => "Took",
        "Toggle" => "Toggled",
        "Train" => "Trained",
        "Turn" => "Turned",
        "Type" => "Typed",
        "Unequip" => "Unequipped",
        "Use" => "Used",
        "View" => "Viewed",
        "Withdraw" => "Withdrew",
        "Write" => "Wrote",
        _ => return None,
    };
    Some(match rest {
        Some(rest) => format!("{past} {}", rest.to_lowercase()),
        None => past.to_owned(),
    })
}

fn log_action(
    data: &GuiData,
    run: &GuiRun,
    action: &str,
    screen: &str,
    element_id: &str,
    entry: Option<usize>,
) -> String {
    let item_name = || -> Option<String> {
        let source = data
            .screens
            .get(screen)
            .and_then(|screen| {
                screen
                    .elements
                    .iter()
                    .find(|element| element.id == element_id)
            })
            .and_then(|element| element.source.clone());
        let source = source.unwrap_or_else(|| {
            if screen == "shop" {
                "shop.items".to_owned()
            } else {
                String::new()
            }
        });
        let source = if source.is_empty() {
            if screen.starts_with("panel-inventory") {
                "inventory.items".to_owned()
            } else {
                source
            }
        } else {
            source
        };
        entry
            .and_then(|entry| list_entry_name(run, &source, entry))
            .or_else(|| {
                run.value("game.amount_item_name")
                    .and_then(GuiValue::as_text)
                    .map(str::to_owned)
            })
    };
    let page = run
        .value("shop.page")
        .and_then(GuiValue::as_text)
        .unwrap_or("");
    let item = item_name();
    match action {
        "shop.pick" => {
            let name = item.unwrap_or_else(|| "Item".to_owned());
            let verb = match page {
                "sell" => "Sold Item",
                "craft" => "Crafted Item",
                _ => "Bought Item",
            };
            format!("{verb}: {name} (would be sent to the server)")
        }
        "amount.confirm-shop-buy" | "message.buy-item" => {
            let name = item.unwrap_or_else(|| "Item".to_owned());
            format!("Bought Item: {name} (would be sent to the server)")
        }
        "amount.confirm-shop-sell" | "message.sell-item" => {
            let name = item.unwrap_or_else(|| "Item".to_owned());
            format!("Sold Item: {name} (would be sent to the server)")
        }
        "message.craft-item" | "crafter.craft" => {
            let name = item.unwrap_or_else(|| "Item".to_owned());
            format!("Crafted Item: {name} (would be sent to the server)")
        }
        _ => {
            let name = past_tense_action(action, &action_name(data, action))
                .unwrap_or_else(|| action_name(data, action));
            if action_has_effects(action) {
                name
            } else {
                format!("{name} (would be sent to the server)")
            }
        }
    }
}

fn normalize_status_line(run: &mut GuiRun) {
    let Some(status) = run.status_message().cloned() else {
        return;
    };
    let Some(category) = status.category.as_deref() else {
        return;
    };
    let prefix = format!("[ {category} ] ");
    let Some(rest) = status.text.strip_prefix(&prefix) else {
        return;
    };
    let full = format!("{prefix}{rest}");
    if run.value("main.status_line").and_then(GuiValue::as_text) == Some(status.full.as_str()) {
        run.set_value("main.status_line", GuiValue::Text(full));
    }
}

fn apply_events(state: &mut TryItState, data: &GuiData, events: &[RunEvent]) {
    let mut last_line: Option<String> = None;
    for event in events {
        let line = match event {
            RunEvent::Action {
                action,
                screen,
                element,
                entry,
            } => log_action(
                data,
                &state.run,
                action,
                screen,
                element.as_deref().unwrap_or(""),
                *entry,
            ),
            RunEvent::Message {
                key: _,
                text,
                category: _,
                hold: _,
            } => format!("Status message: {text}"),
            RunEvent::Sound { key, number: _ } => {
                format!("Played sound: {}", sound_name(data, key))
            }
            RunEvent::Opened { screen } => format!("Opened {}", screen_name(data, screen)),
            RunEvent::Closed { screen } => format!("Closed {}", screen_name(data, screen)),
            RunEvent::Focus { .. } | RunEvent::Changed { .. } => continue,
        };
        if last_line.as_deref() == Some(line.as_str()) {
            continue;
        }
        last_line = Some(line.clone());
        push_log(state, line);
    }
    normalize_status_line(&mut state.run);
}

pub(crate) fn build_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    key: &DocKey,
    screen: &str,
    project: &Project,
) -> TryItDoc {
    let doc_key = key.clone();
    let resize_doc = doc_key.clone();
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gui(GuiMsg::TryIt(TryItMsg::Resize {
                    doc: resize_doc.clone(),
                    width: size.width,
                    height: size.height,
                }))
            }),
    );
    let toolbar = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, 600, TOOLBAR_HEIGHT),
    );
    let action = |action: TryItAction| {
        let doc = doc_key.clone();
        Msg::Gui(GuiMsg::TryIt(TryItMsg::Action { doc, action }))
    };
    let restart = ui.add(
        toolbar,
        Button::new("Restart")
            .with_accessible_name("Restart")
            .with_hint("Start the screen again from the beginning")
            .bounds(4, 3, 70, 24)
            .on_click(action(TryItAction::Restart)),
    );
    let open_screen = ui.add(
        toolbar,
        Button::new("Open Screen")
            .with_accessible_name("Open Screen")
            .with_hint("Open another screen on top of the game")
            .bounds(78, 3, 96, 24)
            .on_click(action(TryItAction::OpenScreen)),
    );
    let show_doc = doc_key.clone();
    let show_areas = ui.add(
        toolbar,
        CheckBox::new("Show Click Areas")
            .with_accessible_name("Show Click Areas")
            .with_hint("Outline every click area over the game")
            .bounds(178, 3, 140, 24)
            .on_change(move |on| {
                Msg::Gui(GuiMsg::TryIt(TryItMsg::Action {
                    doc: show_doc.clone(),
                    action: TryItAction::ShowAreas(on),
                }))
            }),
    );
    let edit_screen = ui.add(
        toolbar,
        Button::new("Edit This Screen")
            .with_accessible_name("Edit This Screen")
            .with_hint(
                "Open the editor for the screen under the last click, with that part selected",
            )
            .bounds(322, 3, 122, 24)
            .on_click(action(TryItAction::EditScreen)),
    );
    let side = ui.add(
        root,
        GroupBox::new("Contents").bounds(0, 0, SIDE_WIDTH, 300),
    );
    let side_toggle = ui.add(
        root,
        Button::new("<<")
            .with_accessible_name("Collapse Contents")
            .with_hint("Collapse or expand the Contents panel")
            .bounds(0, 0, 20, 20)
            .on_click(action(TryItAction::ToggleSide)),
    );
    let change_doc = doc_key.clone();
    let activate_doc = doc_key.clone();
    let props = ui.add(
        side,
        PropertyGrid::new()
            .sort(bevel::PropertySort::None)
            .description(true)
            .with_accessible_name("Contents")
            .bounds(6, 18, SIDE_WIDTH - 12, 276)
            .on_change(move |id, value| {
                Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsChange {
                    doc: change_doc.clone(),
                    id,
                    value,
                }))
            })
            .on_activate(move |id| {
                Msg::Gui(GuiMsg::TryIt(TryItMsg::ContentsActivate {
                    doc: activate_doc.clone(),
                    id,
                }))
            }),
    );
    // The picker is a zero-size popup controller added to the root panel.
    let pick_doc = doc_key.clone();
    let cancel_doc = doc_key.clone();
    let picker = ui.add(
        root,
        PickList::new()
            .with_accessible_name("Choose a record")
            .with_placeholder("Filter\u{2026}")
            .visible_rows(10)
            .width(320)
            .with_empty_text("No matching records")
            .on_pick(move |row| {
                Msg::Gui(GuiMsg::TryIt(TryItMsg::Picked {
                    doc: pick_doc.clone(),
                    row,
                }))
            })
            .on_cancel(Msg::Gui(GuiMsg::TryIt(TryItMsg::PickCancelled {
                doc: cancel_doc.clone(),
            }))),
    );
    let canvas_mouse = doc_key.clone();
    let canvas_key = doc_key.clone();
    let canvas = ui.add(
        root,
        Canvas::new()
            .color(DARK_GROUND)
            .focusable(true)
            .with_accessible_name("Try It game view")
            .bounds(0, TOOLBAR_HEIGHT, 640, 480)
            .on_mouse(move |event| {
                Some(Msg::Gui(GuiMsg::TryIt(TryItMsg::Mouse {
                    doc: canvas_mouse.clone(),
                    event,
                })))
            })
            .on_key(move |event| {
                if event.modifiers.ctrl || event.modifiers.alt || event.modifiers.logo {
                    return None;
                }
                Some(Msg::Gui(GuiMsg::TryIt(TryItMsg::Key {
                    doc: canvas_key.clone(),
                    event: event.clone(),
                })))
            }),
    );
    let split_doc = doc_key.clone();
    let log_splitter = ui.add(
        root,
        Canvas::new()
            .with_accessible_name("Resize What Happened")
            .with_hint("Drag to change the height of the What Happened list")
            .focusable(true)
            .bounds(0, 0, 600, LOG_SPLITTER_HEIGHT)
            .on_mouse(move |event| {
                Some(Msg::Gui(GuiMsg::TryIt(TryItMsg::LogSplit {
                    doc: split_doc.clone(),
                    event,
                })))
            }),
    );
    let bottom = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, 600, BOTTOM_HEIGHT),
    );
    ui.add(
        bottom,
        Label::new("What Happened")
            .show_accel_char(false)
            .bounds(6, 4, 160, 15),
    );
    let clear = ui.add(
        bottom,
        Button::new("Clear")
            .with_accessible_name("Clear")
            .with_hint("Clear the What Happened list")
            .bounds(0, 2, 54, 22)
            .on_click(action(TryItAction::ClearLog)),
    );
    let events = ui.add(
        bottom,
        ListBox::new()
            .with_accessible_name("What Happened")
            .bounds(6, 24, 560, 74),
    );
    let selection = default_selection(project);
    let data = game_data(project);
    let (run, lists, omitted) = make_run(project, &data, &selection, screen, None);
    let mut state = TryItState {
        run,
        selection,
        log: Vec::new(),
        show_areas: false,
        map_builds: 0,
        last_click: None,
        shop_lists: lists,
        map_cache: None,
        scaled_canvas: None,
        inventory_omitted: Vec::new(),
        inventory_drag: None,
        side_collapsed: false,
        side_pref: None,
        log_height: BOTTOM_HEIGHT,
        log_dragging: false,
        log_drag_origin_y: 0,
        log_height_start: BOTTOM_HEIGHT,
        zoom: 1,
        scale: 1.0,
        origin: Point::new(0, 0),
        canvas_w: 640,
        canvas_h: 480,
        arrow_held: false,
        timer: None,
        project_revision: project.revision(),
        gui_generation: project.gui_generation(),
        picker_kind: None,
        picker_entries: Vec::new(),
        picker_screens: Vec::new(),
        picker_names: Vec::new(),
    };
    let opened = format!("Opened {}", screen_name(&data, screen));
    push_log(&mut state, opened);
    log_new_omitted(&mut state, omitted);
    TryItDoc {
        screen: screen.to_owned(),
        width: 600,
        height: 400,
        toolbar,
        restart,
        open_screen,
        show_areas,
        edit_screen,
        side,
        side_toggle,
        props,
        canvas,
        log_splitter,
        bottom,
        clear,
        events,
        picker,
        state,
    }
}

pub(crate) fn layout(ui: &mut Ui<Msg>, doc: &mut TryItDoc, width: i32, height: i32) {
    let width = width.max(360);
    let height = height.max(260);
    doc.width = width;
    doc.height = height;
    let max_log_height = (height - TOOLBAR_HEIGHT - 120).max(MIN_LOG_HEIGHT);
    let bottom_h = doc.state.log_height.clamp(MIN_LOG_HEIGHT, max_log_height);
    doc.state.log_height = bottom_h;
    let bottom_y = height - bottom_h;
    let expanded_side_w = SIDE_WIDTH.min((width / 3).max(150));
    let canvas_h = (bottom_y - LOG_SPLITTER_HEIGHT - TOOLBAR_HEIGHT).max(1);
    if doc.state.side_pref.is_none() {
        let expanded_fits =
            (width - expanded_side_w - 8) >= SCREEN_WIDTH && canvas_h >= SCREEN_HEIGHT;
        let collapsed_fits =
            (width - COLLAPSED_SIDE_WIDTH - 8) >= SCREEN_WIDTH && canvas_h >= SCREEN_HEIGHT;
        doc.state.side_collapsed = !expanded_fits && collapsed_fits;
    }
    let collapsed = doc.state.side_collapsed;
    let side_w = if collapsed {
        COLLAPSED_SIDE_WIDTH
    } else {
        expanded_side_w
    };
    let canvas_w = (width - side_w - 8).max(1);
    ui[doc.toolbar].set_bounds(0, 0, width, TOOLBAR_HEIGHT);
    // Keep the toolbar buttons together on the left at any width.
    ui[doc.restart].set_bounds(4, 3, 70, 24);
    ui[doc.open_screen].set_bounds(78, 3, 96, 24);
    ui[doc.show_areas].set_bounds(178, 3, 140, 24);
    ui[doc.edit_screen].set_bounds(322, 3, 122, 24);

    ui[doc.side].set_visible(!collapsed);
    ui[doc.props].set_visible(!collapsed);
    if collapsed {
        ui[doc.side_toggle].set_caption(">>");
        ui[doc.side_toggle].set_bounds(width - 6 - 20, TOOLBAR_HEIGHT + 3, 20, 20);
    } else {
        let side_x = width - side_w;
        ui[doc.side].set_bounds(side_x, TOOLBAR_HEIGHT, side_w, canvas_h);
        ui[doc.props].set_bounds(6, 18, (side_w - 12).max(20), (canvas_h - 24).max(20));
        ui[doc.side_toggle].set_caption("<<");
        ui[doc.side_toggle].set_bounds(side_x + side_w - 24, TOOLBAR_HEIGHT + 3, 20, 18);
    }
    ui[doc.canvas].set_bounds(0, TOOLBAR_HEIGHT, canvas_w, canvas_h);
    ui[doc.log_splitter].set_bounds(
        0,
        bottom_y - LOG_SPLITTER_HEIGHT,
        width,
        LOG_SPLITTER_HEIGHT,
    );
    ui[doc.bottom].set_bounds(0, bottom_y, width, bottom_h);
    ui[doc.clear].set_bounds(width - 60, 2, 54, 22);
    ui[doc.events].set_bounds(6, 24, (width - 12).max(20), (bottom_h - 28).max(20));

    let face = ui.scheme().button_face;
    let shadow = ui.scheme().button_shadow;
    ui[doc.log_splitter].draw(move |d: &mut Drawing| {
        d.fill_rect(BevelRect::new(0, 0, 10000, LOG_SPLITTER_HEIGHT), face);
        d.line(Point::new(0, 1), Point::new(10000, 1), shadow);
    });

    doc.state.canvas_w = canvas_w;
    doc.state.canvas_h = canvas_h;
    let fit = (f64::from(canvas_w) / f64::from(SCREEN_WIDTH))
        .min(f64::from(canvas_h) / f64::from(SCREEN_HEIGHT));
    let scale = if fit >= 1.0 {
        fit.floor()
    } else {
        fit.clamp(0.05, 1.0)
    };
    doc.state.zoom = if scale >= 1.0 {
        scale.round() as i32
    } else {
        1
    };
    doc.state.scale = scale;
    let drawn_w = (f64::from(SCREEN_WIDTH) * scale).round() as i32;
    let drawn_h = (f64::from(SCREEN_HEIGHT) * scale).round() as i32;
    doc.state.origin = Point::new(
        ((canvas_w - drawn_w) / 2).max(0),
        ((canvas_h - drawn_h) / 2).max(0),
    );
}

pub(crate) fn record_picture_image(
    project: &Project,
    table: &str,
    key: Option<&Key>,
    source: Option<&AppBitmapSource>,
) -> Image {
    let Some(key) = key else {
        return Image::from_rgba(16, 16, vec![0; 16 * 16 * 4]).expect("16x16 RGBA");
    };
    let fallback = eostudio::table_icons::table_icon_in(Some(project), table);
    let Some(source) = source else {
        return fallback;
    };
    let Some(record) = record(project, table, key) else {
        return fallback;
    };
    let Some(schema) = project.schema(table) else {
        return fallback;
    };
    for field in &schema.fields {
        let Some(gfx_file) = field.roles.iter().find_map(|role| match role {
            Role::Graphic(Some(file)) => Some(file.as_str()),
            _ => None,
        }) else {
            continue;
        };
        let Some(Value::Int(raw)) = record.get(&field.name) else {
            continue;
        };
        let Some((bitmap, crop)) = eostudio_render::effects::record_icon_bitmap(gfx_file, *raw)
        else {
            continue;
        };
        let crop = crop.map(|rect| {
            (
                rect.x.max(0) as u32,
                rect.y.max(0) as u32,
                rect.width.max(0) as u32,
                rect.height.max(0) as u32,
            )
        });
        if let Some(image) = crate::gfx_preview::bitmap_thumbnail(source, bitmap, crop, Some(16)) {
            return image;
        }
    }
    fallback
}

const HAIR_COLOR_NAMES: [&str; 10] = [
    "brown", "green", "pink", "red", "blond", "blue", "purple", "luna", "white", "black",
];
const HAIR_COLOR_RGB: [u32; 10] = [
    0x8b5a2b, 0x3c8c3c, 0xe88ab4, 0xb83a3a, 0xe6c96a, 0x3a6fbf, 0x7d3fa0, 0x9aa8c8, 0xe8e8e8,
    0x2a2a2a,
];
const SKIN_FALLBACK_RGB: [u32; 12] = [
    0xf2d3b3, 0xe8c39e, 0xdda97f, 0xd09b6e, 0xc48a5d, 0xb8794d, 0xaa6a42, 0x995c38, 0x884f2f,
    0x764327, 0x64381f, 0x522d18,
];

fn hair_color_names(project: &Project, data: &GuiData) -> Vec<String> {
    let texts = render::gui_texts(project, data);
    (0..10)
        .map(|index| {
            let raw = texts
                .get(&format!("game.{}", 167 + index))
                .map(String::as_str)
                .unwrap_or(HAIR_COLOR_NAMES[index]);
            crate::display::title_case_label(raw)
        })
        .collect()
}

fn hair_color_swatch(index: i64, border: Color) -> Image {
    let rgb = HAIR_COLOR_RGB[index.clamp(0, 9) as usize];
    crate::gui_doc::theme::swatch_image(Color::rgb(rgb), border)
}

fn skin_count(source: Option<&AppBitmapSource>) -> usize {
    source
        .map(crate::gfx_preview::body_skins)
        .unwrap_or(12)
        .clamp(1, 12) as usize
}

fn skin_swatch(source: Option<&AppBitmapSource>, skin: i64, border: Color) -> Image {
    let skin = skin.clamp(0, 11);
    let rgb = source
        .and_then(|source| source.pixels(BitmapRef::new(8, 101)))
        .and_then(|raw| {
            let top = 58 * u32::try_from(skin).ok()?;
            if raw.width < 18 || raw.height < top + 58 {
                return None;
            }
            let mut sums = [0u64; 3];
            let mut count = 0u64;
            for y in top..top + 58 {
                for x in 0..18 {
                    let [r, g, b, a] = raw.pixel(x, y)?;
                    if a > 0 && (r, g, b) != (0, 0, 0) {
                        sums[0] += u64::from(r);
                        sums[1] += u64::from(g);
                        sums[2] += u64::from(b);
                        count += 1;
                    }
                }
            }
            (count > 0).then(|| {
                let channel = |sum: u64| (sum / count).min(255) as u32;
                (channel(sums[0]) << 16) | (channel(sums[1]) << 8) | channel(sums[2])
            })
        })
        .unwrap_or_else(|| SKIN_FALLBACK_RGB[skin as usize]);
    crate::gui_doc::theme::swatch_image(Color::rgb(rgb), border)
}

fn contents_rows(
    ui: &mut Ui<Msg>,
    project: &Project,
    data: &GuiData,
    selection: &Selection,
    source: Option<&AppBitmapSource>,
) -> Vec<PropertyRow> {
    let name = |table: &str, key: Option<&Key>| -> String {
        key.map(|key| crate::display::record_name(project, table, key))
            .unwrap_or_else(|| "(none)".to_owned())
    };
    let row = |id: PropertyId, name: &str, value: String, table: &str, desc: &str| {
        PropertyRow::ellipsis(name, value)
            .id(id)
            .image(table_icon(table))
            .with_description(desc)
    };
    let item_row = |id: PropertyId, label: &str, key: Option<&Key>, desc: &str| {
        PropertyRow::ellipsis(label, name("items", key))
            .id(id)
            .image(record_picture_image(project, "items", key, source))
            .with_description(desc)
    };
    let border = ui.scheme().window_text;
    let records = vec![
        row(
            ID_SHOP,
            "Shop",
            name("shops", selection.shop.as_ref()),
            "shops",
            "The shop whose real items and prices are shown.",
        ),
        row(
            ID_NPC,
            "NPC",
            name("npcs", selection.npc.as_ref()),
            "npcs",
            "The NPC name shown in the shop and inn windows.",
        ),
        row(
            ID_INN,
            "Inn",
            name("inns", selection.inn.as_ref()),
            "inns",
            "The inn whose questions are shown.",
        ),
        row(
            ID_QUEST,
            "Quest",
            name("quests", selection.quest.as_ref()),
            "quests",
            "The quest shown on the Quest book.",
        ),
        PropertyRow::read_only("Message Board", "Sample Posts")
            .id(ID_BOARD)
            .image(table_icon("talk"))
            .with_description("Sample posts are shown; message board posts live on the server, not in the project."),
    ];
    let character = vec![
        row(
            ID_CLASS,
            "Character Class",
            name("classes", selection.class.as_ref()),
            "classes",
            "The character class shown on the paperdoll and in messages.",
        ),
        PropertyRow::choice(
            "Gender",
            ["Female", "Male"],
            usize::from(selection.look.male == Some(true)),
        )
        .id(ID_GENDER)
        .with_description("The character's gender on the map, paperdoll and first character."),
        PropertyRow::integer(
            "Hair Style",
            selection.look.hair_style.clamp(0, 19) as i32,
            0,
            19,
        )
        .id(ID_HAIR_STYLE)
        .with_description("The character's hair style on the map, paperdoll and first character."),
        PropertyRow::choice(
            "Hair Color",
            hair_color_names(project, data),
            selection.look.hair_color.clamp(0, 9) as usize,
        )
        .id(ID_HAIR_COLOR)
        .image(hair_color_swatch(selection.look.hair_color, border))
        .with_description("The character's hair color on the map, paperdoll and first character."),
        PropertyRow::choice(
            "Skin",
            (1..=skin_count(source)).map(|n| format!("Skin {n}")),
            selection
                .look
                .skin
                .clamp(0, skin_count(source).saturating_sub(1) as i64) as usize,
        )
        .id(ID_SKIN)
        .image(skin_swatch(source, selection.look.skin, border))
        .with_description("The character's skin tone on the map, paperdoll and first character."),
        item_row(
            ID_ARMOR,
            "Armor",
            selection.look.armor.as_ref(),
            "The armor worn on the map, paperdoll and first character.",
        ),
        item_row(
            ID_BOOTS,
            "Boots",
            selection.look.boots.as_ref(),
            "The boots worn on the map, paperdoll and first character.",
        ),
        item_row(
            ID_HAT,
            "Hat",
            selection.look.hat.as_ref(),
            "The hat worn on the map, paperdoll and first character.",
        ),
        item_row(
            ID_WEAPON,
            "Weapon",
            selection.look.weapon.as_ref(),
            "The weapon held on the map, paperdoll and first character.",
        ),
        item_row(
            ID_SHIELD,
            "Shield",
            selection.look.shield.as_ref(),
            "The shield or back item worn on the map, paperdoll and first character.",
        ),
        PropertyRow::integer(
            "Gold",
            selection.gold.clamp(0, 99_999_999) as i32,
            0,
            99_999_999,
        )
        .id(ID_GOLD)
        .with_description("Gold carried, shown on the status and bank screens."),
    ];
    let mut inventory = Vec::new();
    for (index, key) in selection.inventory.iter().enumerate() {
        let label = format!("Item {}", index + 1);
        inventory.push(item_row(
            inventory_id(index),
            &label,
            key.as_ref(),
            "An item in the inventory (12 slots).",
        ));
    }
    let world = vec![row(
        ID_MAP,
        "Map",
        name("maps", selection.map.as_ref()),
        "maps",
        "The real map drawn behind the game screen.",
    )];
    vec![
        PropertyRow::category("Records", records)
            .with_description("Project records whose names and data are shown in the game.")
            .expanded(true),
        PropertyRow::category("Character", character)
            .with_description(
                "The character class and look used by the map, paperdoll and first character.",
            )
            .expanded(true),
        PropertyRow::category("Inventory", inventory)
            .with_description("The first 12 project items shown in the inventory.")
            .expanded(true),
        PropertyRow::category("World", world)
            .with_description("The map and surroundings behind the game screen.")
            .expanded(true),
    ]
}

fn refresh_contents(
    ui: &mut Ui<Msg>,
    doc: &TryItDoc,
    project: &Project,
    source: Option<&AppBitmapSource>,
) {
    let rows = contents_rows(
        ui,
        project,
        doc.state.run.data(),
        &doc.state.selection,
        source,
    );
    let selected = ui[doc.props].selected().or(Some(ID_SHOP));
    ui[doc.props].set_rows(rows);
    if let Some(selected) = selected {
        ui[doc.props].set_selected(selected);
    }
}

fn sync_log(ui: &mut Ui<Msg>, doc: &TryItDoc) {
    let lines: Vec<String> = doc.state.log.clone();
    ui[doc.events].set_items(lines);
}

/// A bitmap source that also serves the rendered map image.
struct TryItSource {
    base: AppBitmapSource,
    map: Option<Arc<Rgba8>>,
}

impl BitmapSource for TryItSource {
    fn size(&self, r: BitmapRef) -> Option<(u32, u32)> {
        if r.gfx == MAP_GFX && r.id == MAP_RESOURCE {
            return self.map.as_ref().map(|map| (map.width, map.height));
        }
        self.base.size(r)
    }

    fn pixels(&self, r: BitmapRef) -> Option<Arc<Rgba8>> {
        if r.gfx == MAP_GFX && r.id == MAP_RESOURCE {
            return self.map.clone();
        }
        self.base.pixels(r)
    }

    fn client_tables(&self) -> Arc<eostudio_core::client_tables::ClientTables> {
        self.base.client_tables()
    }

    fn fitted_marker(&self, r: BitmapRef, max_width: u32, max_height: u32) -> Option<BitmapRef> {
        self.base.fitted_marker(r, max_width, max_height)
    }

    fn compose_cell(
        &self,
        width: u32,
        height: u32,
        layers: &[eostudio_render::ComposeLayer],
    ) -> Option<BitmapRef> {
        self.base.compose_cell(width, height, layers)
    }
}

fn map_view_rect(data: &GuiData) -> Option<[i32; 4]> {
    let main = data.screens.get("main")?;
    main.elements
        .iter()
        .find(|element| element.special.as_deref() == Some("map-view"))
        .map(|element| element.rect)
}

fn ensure_map_cache(
    state: &mut TryItState,
    project: &Project,
    source: &AppBitmapSource,
    rect: Option<[i32; 4]>,
) -> Option<([i32; 4], Arc<Rgba8>)> {
    let rect = rect?;
    if rect[2] <= 0 || rect[3] <= 0 {
        return None;
    }
    let key = MapCacheKey {
        map: state.selection.map.clone(),
        revision: project.revision(),
        look: state.selection.look.clone(),
    };
    if let Some(cache) = &state.map_cache
        && cache.key == key
    {
        return Some((rect, cache.pixels.clone()));
    }
    let Some(map_key) = state.selection.map.clone() else {
        state.map_cache = None;
        return None;
    };
    let Some(map) = project.map_documents.get(&map_key) else {
        state.map_cache = None;
        return None;
    };
    let schema = project.map_schema()?;
    let (width, height) = (
        eostudio_core::map_model::map_width(map, schema),
        eostudio_core::map_model::map_height(map, schema),
    );
    if width <= 0 || height <= 0 {
        state.map_cache = None;
        return None;
    }
    let mut view = ClientView::new();
    view.view_size = (rect[2], rect[3]);
    view.zoom = 100;
    view.playing = false;
    view.place = Some(ClientPlace {
        map: map_key,
        x: (width / 2).clamp(0, width - 1),
        y: (height / 2).clamp(0, height - 1),
    });
    let outfit = state.selection.look.clone();
    let gender = if outfit.male == Some(true) {
        Gender::Male
    } else {
        Gender::Female
    };
    let subject = ClientSubject::Body {
        skin: outfit.skin.clamp(0, 11) as u32,
        gender,
        direction: Direction::Down,
        action: CharacterAction::Stand,
        frame: 0,
        weapon: eostudio_core::gfx_frames::PreviewWeapon::Any,
    };
    let built = view.build_scene(project, source, &subject, &outfit);
    let pixels = eostudio_render::rasterise(
        &built.scene,
        source,
        rect[2] as u32,
        rect[3] as u32,
        built.camera,
    );
    let pixels = Arc::new(pixels);
    state.map_builds = state.map_builds.wrapping_add(1);
    state.map_cache = Some(MapCache {
        key,
        pixels: pixels.clone(),
    });
    Some((rect, pixels))
}

fn transform_items(mut items: Vec<gui::DrawItem>, state: &TryItState) -> Vec<gui::DrawItem> {
    let map = state.map_cache.as_ref().map(|cache| cache.pixels.clone());
    let mut out = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        if let gui::DrawKind::Special(special) = &item.kind
            && special.name == "map-view"
        {
            let rect = special.rect;
            if let Some(map) = &map {
                out.push(gui::DrawItem {
                    element: item.element,
                    list_entry: item.list_entry,
                    clip: item.clip,
                    kind: gui::DrawKind::Sprite(gui::DrawSprite {
                        file: u32::from(MAP_GFX),
                        graphic: MAP_RESOURCE,
                        src: [0, 0, map.width as i32, map.height as i32],
                        x: rect[0],
                        y: rect[1],
                        width: map.width as i32,
                        height: map.height as i32,
                        transparent: gui::Transparent::None,
                        alpha: 255,
                        sprite_key: "map".to_owned(),
                        state: None,
                        frame: 0,
                        slices: None,
                    }),
                });
            } else {
                out.push(gui::DrawItem {
                    element: item.element,
                    list_entry: item.list_entry,
                    clip: item.clip,
                    kind: gui::DrawKind::Fill(gui::DrawFill {
                        rect,
                        color: [8, 8, 8],
                        alpha: 255,
                    }),
                });
            }
            continue;
        }
        if matches!(item.kind, gui::DrawKind::Special(_)) {
            // Specials without a Try It renderer are left dark rather than
            // showing a placeholder key on screen.
            continue;
        }
        out.push(item);
    }
    out
}

#[cfg(test)]
pub(crate) fn items_for_test(
    doc: &mut TryItDoc,
    project: &Project,
    source: &AppBitmapSource,
) -> Vec<gui::DrawItem> {
    let rect = if doc.state.run.is_open("main") {
        map_view_rect(doc.state.run.data())
    } else {
        None
    };
    let _ = ensure_map_cache(&mut doc.state, project, source, rect);
    let items = doc.state.run.evaluate();
    transform_items(items, &doc.state)
}

fn render_image(doc: &mut TryItDoc, project: &Project, source: &AppBitmapSource) -> Option<Image> {
    let rect = if doc.state.run.is_open("main") {
        map_view_rect(doc.state.run.data())
    } else {
        None
    };
    let _ = ensure_map_cache(&mut doc.state, project, source, rect);
    let items = doc.state.run.evaluate();
    let items = transform_items(items, &doc.state);
    let map = doc
        .state
        .map_cache
        .as_ref()
        .map(|cache| cache.pixels.clone());
    let try_source = TryItSource {
        base: source.clone(),
        map,
    };
    let fonts = fonts()?;
    let rendered = paint(
        &items,
        SCREEN_WIDTH as u32,
        SCREEN_HEIGHT as u32,
        &try_source,
        fonts,
    );
    Image::from_rgba(SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32, rendered.pixels).ok()
}

pub(crate) fn fit_game_image(image: &Image, dest_w: i32, dest_h: i32) -> Option<Image> {
    let width = dest_w.max(1) as u32;
    let height = dest_h.max(1) as u32;
    if width < SCREEN_WIDTH as u32 || height < SCREEN_HEIGHT as u32 {
        bevel::area_downscale(image, width, height)
    } else {
        Some(image.clone())
    }
}

fn draw_canvas(ui: &mut Ui<Msg>, doc: &mut TryItDoc, image: Option<&Image>, hits: &[gui::HitArea]) {
    let scale = doc.state.scale.max(0.001);
    let origin = doc.state.origin;
    let show_areas = doc.state.show_areas;
    let scheme = ui.scheme().clone();
    let dest_w = (f64::from(SCREEN_WIDTH) * scale).round() as i32;
    let dest_h = (f64::from(SCREEN_HEIGHT) * scale).round() as i32;
    let drawn = match image {
        Some(image) if dest_w < SCREEN_WIDTH || dest_h < SCREEN_HEIGHT => {
            let cached = doc.state.scaled_canvas.as_ref().is_some_and(|cache| {
                cache.width == dest_w
                    && cache.height == dest_h
                    && cache.source.rgba() == image.rgba()
            });
            if cached {
                doc.state
                    .scaled_canvas
                    .as_ref()
                    .map(|cache| cache.scaled.clone())
            } else {
                let scaled = fit_game_image(image, dest_w, dest_h);
                if let Some(scaled) = &scaled {
                    doc.state.scaled_canvas = Some(ScaledCanvas {
                        source: image.clone(),
                        scaled: scaled.clone(),
                        width: dest_w,
                        height: dest_h,
                    });
                }
                scaled
            }
        }
        Some(image) => Some(image.clone()),
        None => None,
    };
    let hits: Vec<gui::HitArea> = if show_areas {
        hits.to_vec()
    } else {
        Vec::new()
    };
    ui[doc.canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(BevelRect::new(0, 0, 100000, 100000), DARK_GROUND);
        if let Some(image) = &drawn {
            d.image_stretched(
                BevelRect::new(
                    origin.x,
                    origin.y,
                    image.width() as i32,
                    image.height() as i32,
                ),
                image,
            );
        }
        if !hits.is_empty() {
            let outline = Color::rgb(0xffe066);
            for hit in &hits {
                let rect = hit.rect;
                if let Some(shape) = &hit.shape {
                    for pair in shape.windows(2) {
                        d.line(
                            Point::new(
                                origin.x + (f64::from(pair[0][0]) * scale).round() as i32,
                                origin.y + (f64::from(pair[0][1]) * scale).round() as i32,
                            ),
                            Point::new(
                                origin.x + (f64::from(pair[1][0]) * scale).round() as i32,
                                origin.y + (f64::from(pair[1][1]) * scale).round() as i32,
                            ),
                            outline,
                        );
                    }
                } else {
                    d.frame_rect(
                        BevelRect::new(
                            origin.x + (f64::from(rect[0]) * scale).round() as i32,
                            origin.y + (f64::from(rect[1]) * scale).round() as i32,
                            ((f64::from(rect[2]) * scale).round() as i32).max(1),
                            ((f64::from(rect[3]) * scale).round() as i32).max(1),
                        ),
                        outline,
                    );
                }
            }
        }
        let _ = &scheme;
    });
}

fn current_hits(run: &mut GuiRun) -> Vec<gui::HitArea> {
    run.evaluate();
    gui::evaluate_with_hits(run.data(), run.state()).hits
}

fn point_in_rect(point: Point, rect: [i32; 4]) -> bool {
    point.x >= rect[0]
        && point.y >= rect[1]
        && point.x < rect[0] + rect[2]
        && point.y < rect[1] + rect[3]
}

fn point_in_polygon(point: Point, points: &[[i32; 2]]) -> bool {
    if points.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let (xi, yi) = (points[i][0], points[i][1]);
        let (xj, yj) = (points[j][0], points[j][1]);
        if ((yi > point.y) != (yj > point.y))
            && ((point.x as f64)
                < ((xj - xi) as f64 * (point.y - yi) as f64 / (yj - yi) as f64 + xi as f64))
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn value_number(data: &GuiData, state: &GuiState, key: &str) -> Option<i64> {
    match state.values.get(key) {
        Some(GuiValue::Number(number)) => Some(*number),
        Some(GuiValue::Text(text)) => text.trim().parse().ok(),
        Some(GuiValue::Flag(flag)) => Some(i64::from(*flag)),
        _ => data
            .values
            .get(key)
            .and_then(|def| def.sample.as_ref())
            .and_then(|value| match value {
                GuiValue::Number(number) => Some(*number),
                GuiValue::Text(text) => text.trim().parse().ok(),
                GuiValue::Flag(flag) => Some(i64::from(*flag)),
                _ => None,
            }),
    }
}

fn element_parent_origin(
    data: &GuiData,
    state: &GuiState,
    screen: &gui::Screen,
    element: &gui::Element,
) -> (i32, i32) {
    let mut chain = Vec::new();
    let mut current = element.parent.clone();
    let mut guard = 0;
    while let Some(id) = current {
        if guard > 32 {
            break;
        }
        guard += 1;
        let Some(parent) = screen.elements.iter().find(|item| item.id == id) else {
            break;
        };
        chain.push((parent.rect[0], parent.rect[1]));
        current = parent.parent.clone();
    }
    let mut origin = (screen.rect[0], screen.rect[1]);
    for (x, y) in chain.into_iter().rev() {
        origin.0 += x;
        origin.1 += y;
    }
    let _ = (data, state);
    origin
}

fn shift_for(data: &GuiData, state: &GuiState, element: &gui::Element) -> (i32, i32) {
    let mut x = 0i64;
    let mut y = 0i64;
    for rule in &element.shift {
        let value = value_number(data, state, &rule.value).unwrap_or(rule.from);
        x += (value - rule.from).saturating_mul(rule.x);
        y += (value - rule.from).saturating_mul(rule.y);
    }
    (x as i32, y as i32)
}

fn corrected_hit_rect(
    data: &GuiData,
    state: &GuiState,
    screen: &gui::Screen,
    area: &gui::HitArea,
) -> [i32; 4] {
    if area.shape.is_some() || area.part.is_some() || area.list_entry.is_some() {
        return area.rect;
    }
    let Some(element) = screen.elements.iter().find(|item| item.id == area.element) else {
        return area.rect;
    };
    if element.hit.is_some() {
        return area.rect;
    }
    let parent = element_parent_origin(data, state, screen, element);
    let (sx, sy) = shift_for(data, state, element);
    [
        parent.0 + element.rect[0] + sx,
        parent.1 + element.rect[1] + sy,
        element.rect[2],
        element.rect[3],
    ]
}

fn hit_at_point(run: &mut GuiRun, x: i32, y: i32) -> Option<(String, gui::HitArea)> {
    run.evaluate();
    let data = run.data();
    let state = run.state();
    let mut screens: Vec<&str> = state.open_screens.iter().map(String::as_str).collect();
    screens.sort_by_key(|key| {
        data.screens
            .get(*key)
            .map(|screen| screen.layer)
            .unwrap_or(i32::MAX)
    });
    let point = Point::new(x, y);
    let evaluation = gui::evaluate_with_hits(data, state);
    for mut hit in evaluation.hits.into_iter().rev() {
        if !hit.drop.is_empty()
            && hit.action.is_none()
            && hit.right_action.is_none()
            && hit.double_action.is_none()
            && hit.drag.is_none()
            && hit.hint.is_none()
            && hit.tooltip.is_none()
        {
            continue;
        }
        let Some(screen) = screens.iter().rev().copied().find(|key| {
            data.screens
                .get(*key)
                .is_some_and(|screen| screen.elements.iter().any(|item| item.id == hit.element))
        }) else {
            continue;
        };
        let Some(screen_data) = data.screens.get(screen) else {
            continue;
        };
        if hit.shape.is_none() {
            hit.rect = corrected_hit_rect(data, state, screen_data, &hit);
        }
        let inside = match &hit.shape {
            Some(shape) => point_in_polygon(point, shape),
            None => point_in_rect(point, hit.rect),
        };
        if inside {
            return Some((screen.to_owned(), hit));
        }
    }
    None
}

const TOOLTIP_PALETTE: [&str; 10] = [
    "#e1e1e1", "#91b7e6", "#d99cd9", "#fac85a", "#faaa46", "#c0bcb0", "#bebebe", "#bec8aa",
    "#f59191", "#f5bef0",
];

fn palette_color(index: i64) -> String {
    if (0..=9).contains(&index) {
        TOOLTIP_PALETTE[index as usize].to_owned()
    } else {
        TOOLTIP_PALETTE[0].to_owned()
    }
}

#[derive(Debug, Clone)]
struct TipLine {
    text: String,
    color: String,
    kind: &'static str,
}

#[derive(Debug, Clone)]
struct ItemTip {
    key: Option<Key>,
    name: String,
    type_value: i64,
    special: i64,
    hp: i64,
    tp: i64,
    min_damage: i64,
    max_damage: i64,
    accuracy: i64,
    evade: i64,
    armor: i64,
    return_damage: i64,
    stats: [i64; 6],
    resists: [i64; 6],
    spec1: i64,
    level_requirement: i64,
    class_key: Option<Key>,
    required: [i64; 6],
    element: i64,
    element_damage: i64,
    weight: i64,
    aoe: i64,
    gender: bool,
}

fn item_tip_from_project(project: &Project, key: &Key) -> Option<ItemTip> {
    let record = record(project, "items", key)?;
    let id = project
        .lock
        .table("items")
        .and_then(|lock| lock.id_of(key))
        .map(i64::from)
        .unwrap_or(0);
    let raw_name = match record.get("name") {
        Some(Value::Str(name)) => name.clone(),
        _ => String::new(),
    };
    let name = if raw_name.trim().is_empty() {
        format!("NoName-{id}")
    } else {
        raw_name
    };
    Some(ItemTip {
        key: Some(key.clone()),
        name,
        type_value: enum_as_int(project, "items", "ItemType", record.get("type")),
        special: enum_as_int(project, "items", "ItemSpecial", record.get("special")),
        hp: record_int(record, "hp"),
        tp: record_int(record, "tp"),
        min_damage: record_int(record, "min_damage"),
        max_damage: record_int(record, "max_damage"),
        accuracy: record_int(record, "accuracy"),
        evade: record_int(record, "evade"),
        armor: record_int(record, "armor"),
        return_damage: record_int(record, "return_damage"),
        stats: [
            record_int(record, "str"),
            record_int(record, "intl"),
            record_int(record, "wis"),
            record_int(record, "agi"),
            record_int(record, "con"),
            record_int(record, "cha"),
        ],
        resists: [
            record_int(record, "light_resistance"),
            record_int(record, "dark_resistance"),
            record_int(record, "earth_resistance"),
            record_int(record, "air_resistance"),
            record_int(record, "water_resistance"),
            record_int(record, "fire_resistance"),
        ],
        spec1: record_int(record, "spec1"),
        level_requirement: record_int(record, "level_requirement"),
        class_key: ref_key(project, "classes", record.get("class_requirement")),
        required: [
            record_int(record, "str_requirement"),
            record_int(record, "int_requirement"),
            record_int(record, "wis_requirement"),
            record_int(record, "agi_requirement"),
            record_int(record, "con_requirement"),
            record_int(record, "cha_requirement"),
        ],
        element: enum_as_int(project, "items", "Element", record.get("element")),
        element_damage: record_int(record, "element_damage"),
        weight: record_int(record, "weight"),
        aoe: record_int(record, "reserved_weapon_target_area"),
        gender: record_int(record, "spec2") != 0,
    })
}

fn row_text(map: &BTreeMap<String, GuiValue>, key: &str) -> String {
    map.get(key)
        .and_then(|value| match value {
            GuiValue::Text(text) => Some(text.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn row_number(map: &BTreeMap<String, GuiValue>, key: &str) -> Option<i64> {
    map.get(key).and_then(GuiValue::as_number)
}

fn item_tip_from_row(row: &BTreeMap<String, GuiValue>) -> Option<ItemTip> {
    let name = {
        let value = row_text(row, "item.name");
        if value.is_empty() {
            row_text(row, "name")
        } else {
            value
        }
    };
    if name.is_empty() {
        return None;
    }
    Some(ItemTip {
        key: None,
        name,
        type_value: row_number(row, "item.type").unwrap_or(0),
        special: row_number(row, "item.special").unwrap_or(0),
        hp: row_number(row, "item.hp").unwrap_or(0),
        tp: row_number(row, "item.tp").unwrap_or(0),
        min_damage: row_number(row, "item.min_damage").unwrap_or(0),
        max_damage: row_number(row, "item.max_damage").unwrap_or(0),
        accuracy: row_number(row, "item.accuracy").unwrap_or(0),
        evade: row_number(row, "item.evade").unwrap_or(0),
        armor: row_number(row, "item.armor").unwrap_or(0),
        return_damage: row_number(row, "item.return_damage").unwrap_or(0),
        stats: [
            row_number(row, "item.str").unwrap_or(0),
            row_number(row, "item.intl").unwrap_or(0),
            row_number(row, "item.wis").unwrap_or(0),
            row_number(row, "item.agi").unwrap_or(0),
            row_number(row, "item.con").unwrap_or(0),
            row_number(row, "item.cha").unwrap_or(0),
        ],
        resists: [0; 6],
        spec1: row_number(row, "item.spec1").unwrap_or(0),
        level_requirement: row_number(row, "item.level_requirement").unwrap_or(0),
        class_key: None,
        required: [0; 6],
        element: row_number(row, "item.element").unwrap_or(0),
        element_damage: row_number(row, "item.element_damage").unwrap_or(0),
        weight: row_number(row, "item.weight").unwrap_or(0),
        aoe: row_number(row, "item.reserved_weapon_target_area").unwrap_or(0),
        gender: row
            .get("item.gender")
            .and_then(GuiValue::as_flag)
            .unwrap_or(false),
    })
}

fn build_item_tip(project: Option<&Project>, row: &BTreeMap<String, GuiValue>) -> Option<ItemTip> {
    let key = row_text(row, "_item.key");
    if let (Some(project), false) = (project, key.is_empty())
        && let Ok(key) = Key::new(key)
        && let Some(tip) = item_tip_from_project(project, &key)
    {
        return Some(tip);
    }
    item_tip_from_row(row)
}

fn capitalize_client_name(name: &str) -> String {
    // eo-verity client/game-0.3.29k/Tmainform.h:342-355 DEFINE_CAPITALIZE:
    // only a string of at least two characters has its first letter upper-cased.
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let rest = chars.as_str();
    if rest.is_empty() {
        return name.to_owned();
    }
    let mut out = first.to_uppercase().collect::<String>();
    out.push_str(rest);
    out
}

fn item_tip_title(item: &ItemTip, count: i64) -> String {
    let count = count.max(1);
    // Ctrl_tooltip.cpp:114-138: Currency is prefixed with its count; the
    // General branch is immediately overwritten by the Currency else, so
    // stacks otherwise read "Name xN".
    if item.type_value == 2 {
        format!("{count} {}", item.name)
    } else if count > 1 {
        format!("{} x{count}", item.name)
    } else {
        item.name.clone()
    }
}

fn item_tip_lines(
    project: Option<&Project>,
    item: &ItemTip,
    count: i64,
    extended: bool,
    show_cursed: bool,
) -> Vec<TipLine> {
    let special = if (0..=5).contains(&item.special) {
        item.special
    } else {
        0
    };
    let title_color = if show_cursed && special == 5 {
        palette_color(8)
    } else {
        palette_color(special)
    };
    let mut lines = vec![TipLine {
        text: item_tip_title(item, count),
        color: title_color,
        kind: "title",
    }];
    if !extended {
        return lines;
    }
    // Ctrl_tooltip.cpp:142-438 Tooltip::ShowItemCount with extended tips on.
    let t = item.type_value;
    let mut type_line = match t {
        0 | 1 => "general item".to_owned(),
        2 => "currency".to_owned(),
        3 => "potion".to_owned(),
        4 => "teleport".to_owned(),
        5 => "transformation".to_owned(),
        6 => "exp reward".to_owned(),
        7 => "skill book".to_owned(),
        8 => "visual document".to_owned(),
        9 => "key".to_owned(),
        12 => {
            if item.gender {
                "male".to_owned()
            } else {
                "female".to_owned()
            }
        }
        10..=21 => {
            if show_cursed && special == 5 {
                "cursed".to_owned()
            } else {
                "wearable".to_owned()
            }
        }
        22 => "beverage".to_owned(),
        23 => "effect".to_owned(),
        24 => "hairdye".to_owned(),
        25 => "medicine".to_owned(),
        26 => "buff*".to_owned(),
        27 => "debuff*".to_owned(),
        28 => "title certificate".to_owned(),
        29 => "hairtool".to_owned(),
        _ => "unknown".to_owned(),
    };
    if t == 3 {
        if item.hp > 0 {
            type_line.push_str(&format!(" + {}hp", item.hp));
        }
        if item.tp > 0 {
            type_line.push_str(&format!(" + {}tp", item.tp));
        }
    }
    if t == 6 && item.spec1 > 0 {
        type_line.push_str(&format!(" + {}", item.spec1));
    }
    match t {
        10 => type_line.push_str(" weapon"),
        11 => type_line.push_str(" shield"),
        12 => type_line.push_str(" clothing"),
        13 => type_line.push_str(" hat"),
        14 => type_line.push_str(" boots"),
        15 => type_line.push_str(" gloves"),
        16 => type_line.push_str(" accessory"),
        17 => type_line.push_str(" belt"),
        18 => type_line.push_str(" necklace"),
        19 => type_line.push_str(" ring"),
        20 => type_line.push_str(" bracelet"),
        21 => type_line.push_str(" bracer"),
        _ => {}
    }
    lines.push(TipLine {
        text: type_line,
        color: palette_color(5),
        kind: "type",
    });
    let stat = |text: String| TipLine {
        text,
        color: palette_color(6),
        kind: "stat",
    };
    if (10..=21).contains(&t) {
        if item.min_damage > 0 || item.max_damage > 0 {
            let mut text = if (1..=5).contains(&item.aoe) {
                "aoe: ".to_owned()
            } else {
                "damage: ".to_owned()
            };
            text.push_str(&format!("{}-{}", item.min_damage, item.max_damage));
            match item.aoe {
                2 => text.push_str(" (3x3)"),
                3 => text.push_str(" (5x5)"),
                4 => text.push_str(" (7x7)"),
                5 => text.push_str(" (9x9)"),
                _ => {}
            }
            lines.push(stat(text));
        }
        if item.element > 0 {
            let element = match item.element {
                1 => " light",
                2 => " dark",
                3 => " earth",
                4 => " air",
                5 => " water",
                6 => " fire",
                _ => "",
            };
            lines.push(stat(format!("damage: {}{}", item.element_damage, element)));
        }
        if item.hp > 0 || item.tp > 0 {
            let mut text = "add+".to_owned();
            if item.hp > 0 {
                text.push_str(&format!(" {}hp", item.hp));
            }
            if item.tp > 0 {
                text.push_str(&format!(" {}tp", item.tp));
            }
            lines.push(stat(text));
        }
        let mut mods = String::new();
        if item.accuracy > 0 {
            mods.push_str(&format!(" {}hit", item.accuracy));
        }
        if item.evade > 0 {
            mods.push_str(&format!(" {}eva", item.evade));
        }
        if item.armor > 0 {
            mods.push_str(&format!(" {}ar", item.armor));
        }
        if item.return_damage > 0 {
            mods.push_str(&format!(" {}rd", item.return_damage));
        }
        if item.accuracy > 0 {
            lines.push(stat(format!("plus+{mods}")));
        } else if item.evade > 0 || item.armor > 0 {
            lines.push(stat(format!("def+{mods}")));
        } else if item.return_damage > 0 {
            lines.push(stat(format!("r.dam+{mods}")));
        }
        let letters = ["s", "i", "w", "a", "c", "ch"];
        let mut text = String::new();
        let mut shown = 0;
        for (index, value) in item.stats.iter().enumerate() {
            if *value > 0 && (index == 5 || shown < 4) {
                text.push_str(&format!(" {value}{}", letters[index]));
                if index < 5 {
                    shown += 1;
                }
            }
        }
        if !text.is_empty() {
            lines.push(stat(format!("stat+{text}")));
        }
        let res_letters = ["l", "d", "e", "a", "w", "f"];
        let mut text = String::new();
        let mut shown = 0;
        for (index, value) in item.resists.iter().enumerate() {
            if *value > 0 && shown < 4 {
                text.push_str(&format!(" {value}{}", res_letters[index]));
                shown += 1;
            }
        }
        if !text.is_empty() {
            lines.push(stat(format!("res+{text}")));
        }
        let mut text = String::new();
        let has_class = item.class_key.is_some();
        if let Some(key) = &item.class_key
            && let Some(project) = project
        {
            let name = crate::display::record_name(project, "classes", key);
            if !name.is_empty() {
                text.push(' ');
                text.push_str(&name);
            }
        }
        if item.level_requirement > 0 {
            if text.is_empty() {
                text.push_str(&format!(" {}LVL", item.level_requirement));
            } else {
                text.push_str(&format!(" ({}LVL)", item.level_requirement));
            }
        }
        if !has_class {
            let mut shown = 0;
            for (index, value) in item.required.iter().enumerate() {
                if *value > 0 && shown < 3 {
                    text.push_str(&format!(" {value}{}", letters[index]));
                    shown += 1;
                }
            }
        }
        if !text.is_empty() {
            lines.push(stat(format!("req:{text}")));
        }
    }
    if t == 5 {
        for _ in 0..2 {
            lines.push(TipLine {
                text: String::new(),
                color: palette_color(6),
                kind: "blank",
            });
        }
    }
    if t == 7
        && let Some(project) = project
        && item.spec1 > 0
        && let Some(key) = project
            .lock
            .table("spells")
            .and_then(|lock| lock.key_of(item.spec1 as u32))
    {
        let name = crate::display::record_name(project, "spells", key);
        if !name.is_empty() {
            lines.push(stat(format!("'{name}'")));
        }
    }
    lines
}

fn tooltip_text_width(text: &str) -> i64 {
    if let Some(fonts) = fonts() {
        <GuiFonts as eostudio_core::gui::TextMetrics>::measure(
            fonts,
            text,
            "MS Sans Serif",
            8,
            false,
        )
        .0 as i64
    } else {
        text.chars().count() as i64 * 6
    }
}

fn tooltip_frame_width(lines: &[TipLine], item: &ItemTip) -> i64 {
    let mut width = 0;
    for line in lines {
        width = width.max(tooltip_text_width(&line.text));
    }
    let title_width = tooltip_text_width(lines.first().map_or("", |line| line.text.as_str())) + 4;
    if item.element > 0 && title_width + 6 > width {
        width = title_width + 6;
    }
    if lines.len() > 6 {
        width += 8;
    }
    width + 20
}

fn tooltip_line_values(lines: &[TipLine]) -> GuiValue {
    let mut rows = Vec::with_capacity(lines.len().max(6));
    for line in lines {
        let mut map = BTreeMap::new();
        map.insert("item.text".to_owned(), GuiValue::Text(line.text.clone()));
        map.insert("item.color".to_owned(), GuiValue::Text(line.color.clone()));
        map.insert("item.kind".to_owned(), GuiValue::Text(line.kind.to_owned()));
        rows.push(GuiValue::Map(map));
    }
    while rows.len() < 6 {
        let mut map = BTreeMap::new();
        map.insert("item.text".to_owned(), GuiValue::Text(String::new()));
        map.insert("item.color".to_owned(), GuiValue::Text(palette_color(6)));
        map.insert("item.kind".to_owned(), GuiValue::Text("blank".to_owned()));
        rows.push(GuiValue::Map(map));
    }
    GuiValue::List(rows)
}

fn find_hover_list<'a>(screen: &'a gui::Screen, hit: &gui::HitArea) -> Option<&'a gui::Element> {
    let mut current = screen
        .elements
        .iter()
        .find(|element| element.id == hit.element)?;
    for _ in 0..32 {
        if current.kind == gui::ElementKind::List {
            return Some(current);
        }
        let parent = current.parent.as_deref()?;
        current = screen
            .elements
            .iter()
            .find(|element| element.id == parent)?;
    }
    None
}

fn absolute_element_origin(
    screen: &gui::Screen,
    origin: (i32, i32),
    id: &str,
) -> Option<(i32, i32)> {
    let mut current = screen.elements.iter().find(|element| element.id == id)?;
    let mut x = origin.0;
    let mut y = origin.1;
    for _ in 0..32 {
        x += current.rect[0];
        y += current.rect[1];
        let Some(parent) = current.parent.as_deref() else {
            return Some((x, y));
        };
        current = screen
            .elements
            .iter()
            .find(|element| element.id == parent)?;
    }
    Some((x, y))
}

pub(crate) fn apply_hover_messages(run: &mut GuiRun, project: Option<&Project>, x: i32, y: i32) {
    run.set_value("inventory.tooltip_visible", GuiValue::Flag(false));
    let Some((screen_key, hit)) = hit_at_point(run, x, y) else {
        return;
    };
    let Some(entry) = hit.list_entry else {
        return;
    };
    let Some(screen) = run.data().screens.get(&screen_key).cloned() else {
        return;
    };
    let Some(list) = find_hover_list(&screen, &hit).cloned() else {
        return;
    };
    let Some(source) = list.source.clone() else {
        return;
    };
    let Some(GuiValue::List(rows)) = run.value(&source).cloned() else {
        return;
    };
    let Some(GuiValue::Map(map)) = rows.get(entry).cloned() else {
        return;
    };
    let Some(item) = build_item_tip(project, &map) else {
        return;
    };
    let amount = row_number(&map, "item.amount")
        .or_else(|| row_number(&map, "item.shown_amount"))
        .unwrap_or(1)
        .max(1);
    let carried: i64 = run
        .value("status.weight")
        .and_then(GuiValue::as_number)
        .or_else(|| {
            run.value("inventory.items").and_then(|value| match value {
                GuiValue::List(rows) => Some(
                    rows.iter()
                        .filter_map(|row| match row {
                            GuiValue::Map(map) => {
                                map.get("item.weight").and_then(GuiValue::as_number)
                            }
                            _ => None,
                        })
                        .sum::<i64>(),
                ),
                _ => None,
            })
        })
        .unwrap_or(0);
    let max_weight = run
        .value("status.max_weight")
        .and_then(GuiValue::as_number)
        .unwrap_or(100);
    let carried_text = format!("{carried} / {max_weight} carried.");
    let total = if item.weight > 0 && amount > 1 {
        format!("{} total, ", item.weight * amount)
    } else {
        String::new()
    };
    run.set_value("message.item_name", GuiValue::Text(item.name.clone()));
    run.set_value(
        "message.item_title",
        GuiValue::Text(capitalize_client_name(&item.name)),
    );
    run.set_value(
        "message.inventory_hover_text",
        GuiValue::Text(item.name.clone()),
    );
    run.set_value("message.item_weight", GuiValue::Number(item.weight));
    run.set_value("message.item_total", GuiValue::Text(total));
    run.set_value(
        "message.carried_weight",
        GuiValue::Text(carried_text.clone()),
    );
    let page = run
        .value("shop.page")
        .and_then(GuiValue::as_text)
        .unwrap_or("")
        .to_owned();
    let is_shop = screen_key == "shop";
    let is_buy = page == "buy";
    let price = row_number(&map, "item.price").unwrap_or(0);
    let gold_name = run
        .value("message.gold_name")
        .and_then(GuiValue::as_text)
        .unwrap_or("gold")
        .to_owned();
    run.set_value(
        "message.shop_price_part",
        GuiValue::Text(if is_shop && is_buy {
            format!(", {price} {gold_name}")
        } else {
            String::new()
        }),
    );
    let class_part = item
        .class_key
        .as_ref()
        .and_then(|key| project.map(|project| crate::display::record_name(project, "classes", key)))
        .filter(|name| !name.is_empty())
        .map(|name| format!(", {name}"))
        .unwrap_or_default();
    run.set_value("message.shop_class_part", GuiValue::Text(class_part));
    run.set_value(
        "message.shop_weight_part",
        GuiValue::Text(if item.weight > 0 {
            format!(", {} weight", item.weight)
        } else {
            String::new()
        }),
    );
    run.set_value(
        "message.shop_carried_part",
        GuiValue::Text(if is_shop && is_buy && item.weight > 0 {
            format!(", {carried_text}")
        } else {
            String::new()
        }),
    );
    let preview_title = item_tip_title(&item, amount);
    run.set_value(
        "inventory.hover_status",
        GuiValue::Text(preview_title.clone()),
    );
    let Some(tooltip) = &hit.tooltip else {
        return;
    };
    let extended = match tooltip.screen.as_str() {
        "inventory-tooltip" => run.data().values.contains_key("item_tooltip.lines"),
        "tooltip" => run.data().values.contains_key("tooltip.lines"),
        _ => false,
    };
    if tooltip.screen == "inventory-tooltip" {
        let lines = item_tip_lines(project, &item, amount, extended, false);
        let width = tooltip_frame_width(&lines, &item);
        let identity = format!(
            "inventory:{}:{}:{amount}",
            item.key
                .as_ref()
                .map(Key::as_str)
                .unwrap_or(item.name.as_str()),
            extended
        );
        let previous = run
            .value("_tooltip.identity")
            .and_then(GuiValue::as_text)
            .map(str::to_owned);
        if previous.as_deref() != Some(identity.as_str()) {
            run.set_value("inventory-tooltip.scroll", GuiValue::Number(0));
            run.set_value("_tooltip.identity", GuiValue::Text(identity));
        }
        let size = row_number(&map, "item.size").unwrap_or_else(|| {
            if row_number(&map, "item.columns").unwrap_or(1) > 1 {
                4
            } else {
                0
            }
        });
        let wide = size > 3;
        let column = row_number(&map, "item.column").unwrap_or(0);
        let row = row_number(&map, "item.row").unwrap_or(0);
        if extended {
            let height = 8 + 15 * lines.len().min(6) as i64;
            let anchor_x = 26 * (column + i64::from(wide));
            let anchor_y = 26 * row;
            let base_left = 145 + anchor_x;
            let base_top = 342 + anchor_y;
            let mut left = base_left;
            if 549 < base_left + width {
                left = base_left - width - 36 - if wide { 26 } else { 0 };
            }
            let top = if base_top + height > 446 {
                446 - 10 - height
            } else {
                base_top
            };
            let scroll = run
                .value("inventory-tooltip.scroll")
                .and_then(GuiValue::as_number)
                .unwrap_or(0);
            run.set_value("item_tooltip.lines", tooltip_line_values(&lines));
            run.set_value(
                "item_tooltip.line_count",
                GuiValue::Number(lines.len() as i64),
            );
            run.set_value("item_tooltip.width", GuiValue::Number(width));
            run.set_value("item_tooltip.height", GuiValue::Number(height));
            run.set_value("item_tooltip.left", GuiValue::Number(left));
            run.set_value("item_tooltip.top", GuiValue::Number(top));
            run.set_value("item_tooltip.scroll_x", GuiValue::Number(left + width - 12));
            run.set_value("item_tooltip.scroll_up_y", GuiValue::Number(top + 25));
            run.set_value("item_tooltip.scroll_down_y", GuiValue::Number(top + 85));
            run.set_value(
                "item_tooltip.scroll_down_visible",
                GuiValue::Flag(lines.len() > 6 && (lines.len() as i64 - 6) > scroll),
            );
            run.set_value("item_tooltip.transform_visible", GuiValue::Flag(false));
            run.set_value("inventory.tooltip_visible", GuiValue::Flag(true));
        } else {
            // 0.0.28: one-line tooltip, values.panels.toml item_tooltip.*.
            let text_width = tooltip_text_width(&preview_title);
            let width = text_width + 20;
            let extra_cols = i64::from(wide);
            let extra_rows = if wide { size - 4 } else { size };
            let column = row_number(&map, "item.column").unwrap_or(0);
            let row = row_number(&map, "item.row").unwrap_or(0);
            let hover_col_end = column + extra_cols;
            let hover_row_end = row + extra_rows;
            let mut left = 26 * hover_col_end + 145;
            if 26 * hover_col_end + text_width + 165 >= 474 {
                let flipped = 26 * column + 87 - text_width;
                if flipped >= 145 {
                    left = flipped;
                }
            }
            let top = 26 * hover_row_end + 342;
            let color = match item.special {
                1 | 2 => "#f5c89c",
                3 | 4 => "#fff0a5",
                _ => "#e1e1e1",
            };
            run.set_value("item_tooltip.width", GuiValue::Number(width));
            run.set_value("item_tooltip.height", GuiValue::Number(18));
            run.set_value("item_tooltip.left", GuiValue::Number(left));
            run.set_value("item_tooltip.top", GuiValue::Number(top));
            run.set_value("item_tooltip.color", GuiValue::Text(color.to_owned()));
            run.set_value("inventory.tooltip_visible", GuiValue::Flag(true));
        }
        return;
    }
    if tooltip.screen != "tooltip" {
        return;
    }
    let origin = run
        .screen_place(&screen_key)
        .map(|place| (place[0], place[1]))
        .unwrap_or((screen.rect[0], screen.rect[1]));
    let count = if screen_key == "shop" && list.id == "items" {
        1
    } else {
        amount
    };
    let lines = item_tip_lines(project, &item, count, extended, false);
    let width = tooltip_frame_width(&lines, &item);
    let height = 8 + 15 * lines.len().min(6) as i64;
    let cell = list
        .cell
        .unwrap_or([list.rect[2].max(1), list.rect[3].max(1)]);
    let list_origin = absolute_element_origin(&screen, origin, &list.id).unwrap_or(origin);
    let col = i64::from(
        (hit.rect[0] - list_origin.0)
            .div_euclid(cell[0].max(1))
            .max(0),
    );
    let row = i64::from(
        (hit.rect[1] - list_origin.1)
            .div_euclid(cell[1].max(1))
            .max(0),
    );
    let origin = (i64::from(origin.0), i64::from(origin.1));
    let placement = match (screen_key.as_str(), list.id.as_str()) {
        ("shop", "items") => Some((76 + origin.0, 50 + 37 * row + origin.1, 630, 63, false)),
        ("locker", "items") => Some((
            76 + 57 * col + origin.0,
            50 + 37 * row + origin.1,
            630,
            63,
            false,
        )),
        ("trade", "partner-items") => {
            Some((76 + origin.0, 49 + 37 * row + origin.1, 630, 63, false))
        }
        ("crafter", "ingredients") => Some((
            80 + i64::from(hit.rect[0]),
            36 + i64::from(hit.rect[1]),
            630,
            83,
            true,
        )),
        _ => None,
    };
    let Some((base_left, base_top, flip_edge, flip_gap, centered)) = placement else {
        return;
    };
    let mut left = base_left;
    if flip_edge > 0 && flip_edge < base_left + width {
        left = base_left - width - flip_gap;
    }
    let top = if centered {
        base_top - height / 2
    } else {
        base_top
    };
    let identity = format!(
        "{}:{}:{}:{}:{count}:{extended}",
        tooltip.screen,
        screen_key,
        list.id,
        item.key
            .as_ref()
            .map(Key::as_str)
            .unwrap_or(item.name.as_str())
    );
    let previous = run
        .value("_tooltip.identity")
        .and_then(GuiValue::as_text)
        .map(str::to_owned);
    if previous.as_deref() != Some(identity.as_str()) {
        run.set_value("tooltip.scroll", GuiValue::Number(0));
        run.set_value("_tooltip.identity", GuiValue::Text(identity));
    }
    let scroll = run
        .value("tooltip.scroll")
        .and_then(GuiValue::as_number)
        .unwrap_or(0);
    run.set_value("tooltip.lines", tooltip_line_values(&lines));
    run.set_value("tooltip.line_count", GuiValue::Number(lines.len() as i64));
    run.set_value("tooltip.width", GuiValue::Number(width));
    run.set_value("tooltip.height", GuiValue::Number(height));
    run.set_value("tooltip.left", GuiValue::Number(left));
    run.set_value("tooltip.top", GuiValue::Number(top));
    run.set_value("tooltip.scroll_x", GuiValue::Number(left + width - 12));
    run.set_value("tooltip.scroll_up_y", GuiValue::Number(top + 25));
    run.set_value("tooltip.scroll_down_y", GuiValue::Number(top + 85));
    run.set_value(
        "tooltip.scroll_down_visible",
        GuiValue::Flag(lines.len() > 6 && (lines.len() as i64 - 6) > scroll),
    );
}

fn rerender(
    ui: &mut Ui<Msg>,
    doc: &mut TryItDoc,
    project: Option<&Project>,
    source: Option<&AppBitmapSource>,
) {
    let (Some(project), Some(source)) = (project, source) else {
        draw_canvas(ui, doc, None, &[]);
        return;
    };
    let image = render_image(doc, project, source);
    let hits = if doc.state.show_areas {
        current_hits(&mut doc.state.run)
    } else {
        Vec::new()
    };
    draw_canvas(ui, doc, image.as_ref(), &hits);
    sync_log(ui, doc);
}

fn rebuild_doc(
    ui: &mut Ui<Msg>,
    doc: &mut TryItDoc,
    project: Option<&Project>,
    source: Option<&AppBitmapSource>,
    preserve: bool,
) {
    let Some(project) = project else {
        return;
    };
    let data = game_data(project);
    let preserved = if preserve {
        Some(preserve_from_run(&doc.state.run, &data))
    } else {
        None
    };
    let (run, lists, omitted) = make_run(
        project,
        &data,
        &doc.state.selection,
        &doc.screen,
        preserved.as_ref(),
    );
    doc.state.run = run;
    doc.state.shop_lists = lists;
    log_new_omitted(&mut doc.state, omitted);
    doc.state.last_click = None;
    if !preserve {
        doc.state.map_cache = None;
    }
    doc.state.project_revision = project.revision();
    doc.state.gui_generation = project.gui_generation();
    refresh_contents(ui, doc, project, source);
    rerender(ui, doc, Some(project), source);
}

pub(crate) fn open_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, preview_tab: bool) {
    let DocKey::GuiTryIt(screen_key) = key else {
        return;
    };
    let screen_key = screen_key.clone();
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    if !game_data(&project).screens.contains_key(&screen_key) {
        status::set_message(ui, app.status, "That Interface screen no longer exists");
        return;
    }
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let root = Panel::new().bevel_outer(Bevel::None).focus_scope(true);
    let (panel, root) = ui.dock_document(
        app.dock,
        bevel::DockPanel::new(title.as_str())
            .id(id)
            .with_hint(format!("Try It: {screen_key}"))
            .preview(preview_tab),
        root,
    );
    let mut doc = build_document(ui, root, key, &screen_key, &project);
    doc.state.side_pref = app.settings.try_it_side_collapsed;
    doc.state.side_collapsed = doc.state.side_pref.unwrap_or(false);
    doc.state.log_height = app
        .settings
        .try_it_log_height
        .unwrap_or(BOTTOM_HEIGHT)
        .clamp(MIN_LOG_HEIGHT, 600);
    let width = 760;
    let height = 480;
    layout(ui, &mut doc, width, height);
    refresh_contents(ui, &doc, &project, app.bitmaps.as_ref());
    {
        let source = app.bitmaps.as_ref();
        if let (Some(source), Some(open)) = (source, app.open.as_ref()) {
            render_image(&mut doc, &open.project, source);
        }
    }
    let mut document = crate::documents::Document::new(key.clone(), panel, None, None, None);
    document.preview = preview_tab;
    document.gui_try_it = Some(doc);
    app.documents.push(document);
    let index = app.documents.len() - 1;
    let project = app.open.as_ref().map(|open| open.project.clone());
    let source = app.bitmaps.clone();
    if let (Some(project), Some(source)) = (project.as_deref(), source.as_ref())
        && let Some(doc) = app.documents[index].gui_try_it.as_mut()
    {
        let image = render_image(doc, project, source);
        let hits = current_hits(&mut doc.state.run);
        draw_canvas(ui, doc, image.as_ref(), &hits);
        sync_log(ui, doc);
    }
    ui.activate_panel(panel);
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

/// Refreshes every open Try It tab after a project or GUI data change.
pub(crate) fn refresh_all(app: &mut App, ui: &mut Ui<Msg>, project: &Project) {
    let keys: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| document.gui_try_it.is_some())
        .map(|document| document.key.clone())
        .collect();
    if keys.is_empty() {
        return;
    }
    let revision = project.revision();
    let generation = project.gui_generation();
    let data = game_data(project);
    let source = app.bitmaps.clone();
    for key in keys {
        let Some(index) = app
            .documents
            .iter()
            .position(|document| document.key == key)
        else {
            continue;
        };
        let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
            continue;
        };
        let stale =
            doc.state.project_revision != revision || doc.state.gui_generation != generation;
        if !stale {
            continue;
        }
        let preserved = preserve_from_run(&doc.state.run, &data);
        let (run, lists, omitted) = make_run(
            project,
            &data,
            &doc.state.selection,
            &doc.screen,
            Some(&preserved),
        );
        doc.state.run = run;
        doc.state.shop_lists = lists;
        log_new_omitted(&mut doc.state, omitted);
        doc.state.project_revision = revision;
        doc.state.gui_generation = generation;
        if doc
            .state
            .map_cache
            .as_ref()
            .is_some_and(|cache| cache.key.revision != revision)
        {
            doc.state.map_cache = None;
        }
        let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
            continue;
        };
        refresh_contents(ui, doc, project, source.as_ref());
        rerender(ui, doc, Some(project), source.as_ref());
        let title = format!(
            "Try It: {}",
            data.screens
                .get(&doc.screen)
                .map(|screen| screen.name.clone())
                .unwrap_or_else(|| crate::display::humanize_slug(&doc.screen))
        );
        let panel = app.documents[index].panel;
        ui.set_panel_caption(panel, title);
    }
}

pub(crate) fn focus_document(ui: &mut Ui<Msg>, doc: &TryItDoc) {
    ui.focus(doc.canvas);
}

pub(crate) fn cancel_timers(ui: &mut Ui<Msg>, doc: &mut TryItDoc) {
    if let Some(timer) = doc.state.timer.take() {
        ui.kill_timer(timer);
    }
    doc.state.arrow_held = false;
}

fn schedule_tick(ui: &mut Ui<Msg>, doc: &mut TryItDoc, key: &DocKey) {
    if doc.state.timer.is_some() {
        return;
    }
    let doc_key = key.clone();
    doc.state.timer = Some(ui.set_timer(
        std::time::Duration::from_millis(100),
        Msg::Gui(GuiMsg::TryIt(TryItMsg::Tick { doc: doc_key })),
    ));
}

fn picker_anchor(ui: &Ui<Msg>, doc: &TryItDoc) -> Option<BevelRect> {
    ui.widget_rect(doc.props)
}

fn open_picker(
    ui: &mut Ui<Msg>,
    doc: &mut TryItDoc,
    project: &Project,
    service: Option<&eostudio::thumbs::ThumbService>,
    kind: PickerKind,
) -> bool {
    let (rows, entries, screens, names) = match &kind {
        PickerKind::Row(id) if look_slot_for_id(*id).is_some() => {
            let slot = look_slot_for_id(*id).expect("outfit slot");
            let (entries, rows) =
                crate::editor::ref_field::build_outfit_picker_rows(project, slot, service);
            let names: Vec<(String, String)> = entries
                .iter()
                .map(|entry| (entry.label.clone(), entry.label.clone()))
                .collect();
            let entries: Vec<Option<Key>> = entries.into_iter().map(|entry| entry.key).collect();
            (rows, entries, Vec::new(), names)
        }
        PickerKind::Row(id) => {
            let table = if *id == ID_SHOP {
                "shops"
            } else if *id == ID_NPC {
                "npcs"
            } else if *id == ID_INN {
                "inns"
            } else if *id == ID_CLASS {
                "classes"
            } else if matches!(
                *id,
                ID_GOLD | ID_GENDER | ID_HAIR_STYLE | ID_HAIR_COLOR | ID_SKIN | ID_BOARD
            ) {
                return false;
            } else if *id == ID_MAP {
                "maps"
            } else if id.get() >= ID_INVENTORY_BASE {
                "items"
            } else {
                return false;
            };
            if *id == ID_QUEST {
                let keys = sorted_quest_keys(project);
                if keys.is_empty() {
                    return false;
                }
                let rows: Vec<bevel::PickRow> = keys
                    .iter()
                    .map(|key| bevel::PickRow::new(crate::display::quest_name(project, key)))
                    .collect();
                let entries: Vec<Option<Key>> = keys.into_iter().map(Some).collect();
                let names: Vec<(String, String)> = entries
                    .iter()
                    .map(|key| {
                        let key = key.clone();
                        let label = key
                            .as_ref()
                            .map(|key| crate::display::quest_name(project, key))
                            .unwrap_or_else(|| "(none)".to_owned());
                        (label.clone(), label)
                    })
                    .collect();
                (rows, entries, Vec::new(), names)
            } else if *id == ID_MAP {
                let (entries, rows) = crate::editor::ref_field::map_picker_rows(project, service);
                let entries: Vec<Option<Key>> =
                    entries.into_iter().map(|entry| entry.key).collect();
                let names: Vec<(String, String)> = rows
                    .iter()
                    .map(|row| (row.text.clone(), row.text.clone()))
                    .collect();
                (rows, entries, Vec::new(), names)
            } else {
                let (entries, rows) =
                    crate::editor::ref_field::build_picker_rows(project, table, service);
                let names: Vec<(String, String)> = entries
                    .iter()
                    .map(|entry| (entry.label.clone(), entry.label.clone()))
                    .collect();
                let entries: Vec<Option<Key>> =
                    entries.into_iter().map(|entry| entry.key).collect();
                (rows, entries, Vec::new(), names)
            }
        }
        PickerKind::OpenScreen => {
            let data = game_data(project);
            let mut screens: Vec<&gui::Screen> = data.screens.values().collect();
            screens.sort_by_key(|screen| screen.name.to_lowercase());
            let rows: Vec<bevel::PickRow> = screens
                .iter()
                .map(|screen| {
                    let kind = match screen.kind {
                        ScreenKind::Screen => "Screen",
                        ScreenKind::Panel => "Panel",
                        ScreenKind::Window => "Window",
                        ScreenKind::Box => "Box",
                        ScreenKind::Popup => "Popup",
                        ScreenKind::Overlay => "Overlay",
                    };
                    bevel::PickRow::new(screen.name.clone()).detail(kind)
                })
                .collect();
            let screens: Vec<Option<String>> = screens
                .iter()
                .map(|screen| Some(screen.key.clone()))
                .collect();
            let names: Vec<(String, String)> = screens
                .iter()
                .map(|key| {
                    let key = key.clone().unwrap_or_default();
                    let label = data
                        .screens
                        .get(&key)
                        .map(|screen| screen.name.clone())
                        .unwrap_or_default();
                    (label.clone(), label)
                })
                .collect();
            (rows, Vec::new(), screens, names)
        }
    };
    if rows.is_empty() {
        return false;
    }
    let anchor = picker_anchor(ui, doc);
    ui[doc.picker].set_filter("");
    ui[doc.picker].set_rows(rows);
    doc.state.picker_kind = Some(kind);
    doc.state.picker_entries = entries;
    doc.state.picker_screens = screens;
    doc.state.picker_names = names;
    if let Some(anchor) = anchor {
        ui.open_pick_list(doc.picker, anchor);
    }
    true
}

fn finish_pick(
    ui: &mut Ui<Msg>,
    doc: &mut TryItDoc,
    project: Option<&Project>,
    source: Option<&AppBitmapSource>,
    row: usize,
) {
    ui.close_pick_list(doc.picker);
    let Some(kind) = doc.state.picker_kind.take() else {
        return;
    };
    match kind {
        PickerKind::OpenScreen => {
            if let Some(Some(screen)) = doc.state.picker_screens.get(row).cloned() {
                let data = project.map(game_data).unwrap_or_default();
                let events = doc.state.run.script(&[&format!("open {screen}")]);
                apply_events(&mut doc.state, &data, &events);
                sync_page_lists(&mut doc.state.run, &doc.state.shop_lists);
                rerender(ui, doc, project, source);
            }
        }
        PickerKind::Row(id) => {
            let key = doc.state.picker_entries.get(row).cloned().flatten();
            let mut changed = false;
            if let Some(slot) = look_slot_for_id(id) {
                doc.state.selection.look.set(slot, key);
                doc.state.map_cache = None;
                changed = true;
            } else if id == ID_QUEST {
                doc.state.selection.quest = key;
                changed = true;
            } else if let Some(index) = id.get().checked_sub(ID_INVENTORY_BASE) {
                if let Some(slot) = doc.state.selection.inventory.get_mut(index as usize) {
                    *slot = key;
                    doc.state.selection.inventory_places.clear();
                    changed = true;
                }
            } else if let Some(key) = key {
                match id {
                    ID_SHOP => {
                        doc.state.selection.shop = Some(key.clone());
                        if let Some(project) = project
                            && let Some(npc) = shop_npc(project, &key)
                        {
                            doc.state.selection.npc = Some(npc);
                        }
                        changed = true;
                    }
                    ID_NPC => {
                        doc.state.selection.npc = Some(key);
                        changed = true;
                    }
                    ID_INN => {
                        doc.state.selection.inn = Some(key);
                        changed = true;
                    }
                    ID_CLASS => {
                        doc.state.selection.class = Some(key);
                        changed = true;
                    }
                    ID_MAP => {
                        doc.state.selection.map = Some(key);
                        doc.state.map_cache = None;
                        changed = true;
                    }
                    _ => {}
                }
            }
            if changed {
                rebuild_doc(ui, doc, project, source, true);
            }
        }
    }
    doc.state.picker_entries.clear();
    doc.state.picker_screens.clear();
    doc.state.picker_names.clear();
}

fn handle_key(
    ui: &mut Ui<Msg>,
    key: &DocKey,
    doc: &mut TryItDoc,
    event: &KeyEvent,
    data: &GuiData,
    project: Option<&Project>,
    source: Option<&AppBitmapSource>,
) -> bool {
    if !event.pressed {
        return false;
    }
    let mut focus_back = false;
    let mut events = Vec::new();
    match event.key {
        BevelKey::Escape => {
            let before_open = doc.state.run.open_screens().to_vec();
            let before_focus = doc.state.run.focused().map(str::to_owned);
            events.extend(doc.state.run.key("escape"));
            let closed = doc.state.run.open_screens() != before_open
                || doc.state.run.focused().map(str::to_owned) != before_focus;
            if !closed {
                focus_back = true;
            }
        }
        BevelKey::Tab => {
            let name = if event.modifiers.shift {
                "shift+tab"
            } else {
                "tab"
            };
            events.extend(doc.state.run.key(name));
        }
        BevelKey::Enter => events.extend(doc.state.run.key("enter")),
        BevelKey::Backspace => events.extend(doc.state.run.key("backspace")),
        _ => {
            if let Some(text) = &event.text {
                events.extend(doc.state.run.text(text));
            } else if let BevelKey::Char(ch) = event.key
                && !event.modifiers.ctrl
                && !event.modifiers.alt
                && !event.modifiers.logo
            {
                events.extend(doc.state.run.text(&ch.to_string()));
            }
        }
    }
    apply_events(&mut doc.state, data, &events);
    sync_page_lists(&mut doc.state.run, &doc.state.shop_lists);
    if focus_back {
        // Nothing is open: leave the game view so the app's normal keyboard
        // navigation works again.
        let target = doc.restart;
        ui.focus(target);
    }
    let _ = key;
    rerender(ui, doc, project, source);
    focus_back
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: TryItMsg) {
    match message {
        TryItMsg::Resize {
            doc: key,
            width,
            height,
        } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                return;
            };
            if doc.width == width && doc.height == height {
                return;
            }
            layout(ui, doc, width, height);
            rerender(ui, doc, project.as_deref(), source.as_ref());
        }
        TryItMsg::Mouse { doc: key, event } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            match event.kind {
                MouseKind::Move | MouseKind::Enter => {
                    app.set_status_hint(ui, "Click and type in the game; Esc closes the top window")
                }
                MouseKind::Leave => app.clear_status_hint(ui),
                _ => {}
            }
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                return;
            };
            let logical = doc.state.logical_point(event.position);
            let (lx, ly) = (logical.x, logical.y);
            if matches!(event.kind, MouseKind::Move) {
                if doc.state.inventory_drag.is_some() {
                    doc.state
                        .run
                        .set_value("inventory.tooltip_visible", GuiValue::Flag(false));
                } else {
                    apply_hover_messages(&mut doc.state.run, project.as_deref(), lx, ly);
                }
                let events = doc.state.run.pointer_move(lx, ly);
                if events.is_empty() {
                    normalize_status_line(&mut doc.state.run);
                } else {
                    let data = project.as_deref().map(game_data).unwrap_or_default();
                    apply_events(&mut doc.state, &data, &events);
                }
                sync_page_lists(&mut doc.state.run, &doc.state.shop_lists);
                rerender(ui, doc, project.as_deref(), source.as_ref());
                return;
            }
            let data = project.as_deref().map(game_data).unwrap_or_default();
            let mut events = Vec::new();
            let mut start_timer = false;
            let mut stop_timer = false;
            match event.kind {
                MouseKind::Move => {}
                MouseKind::Down(button) => {
                    let left_button = matches!(button, MouseButton::Left);
                    let button = match button {
                        MouseButton::Left => RunButton::Left,
                        MouseButton::Right => RunButton::Right,
                        MouseButton::Middle | MouseButton::Back | MouseButton::Forward => {
                            RunButton::Left
                        }
                    };
                    let mut drag_entry = None;
                    if let Some((screen, hit)) = hit_at_point(&mut doc.state.run, lx, ly) {
                        let is_inventory_grid = left_button
                            && screen == "panel-inventory"
                            && original_element_id(&screen, &hit.element) == "grid";
                        if is_inventory_grid {
                            drag_entry = hit.list_entry;
                        }
                        let element = original_element_id(&screen, &hit.element);
                        doc.state.last_click = Some(LastClick {
                            screen,
                            element: Some(element),
                        });
                        if matches!(hit.part.as_deref(), Some("up") | Some("down")) {
                            start_timer = true;
                        }
                    } else {
                        doc.state.last_click = None;
                    }
                    if let Some(entry) = drag_entry
                        && let Some(drag) = start_inventory_drag(&mut doc.state.run, entry)
                    {
                        doc.state.inventory_drag = Some(drag);
                    }
                    events.extend(doc.state.run.pointer_down(lx, ly, button));
                }
                MouseKind::Up(_) => {
                    stop_timer = true;
                    let dragging = doc.state.inventory_drag.is_some();
                    events.extend(doc.state.run.pointer_up(lx, ly));
                    if dragging {
                        events.retain(|event| {
                            !matches!(
                                event,
                                RunEvent::Action { action, screen, .. }
                                    if action == "inventory.grid-click"
                                        && screen == "panel-inventory"
                            )
                        });
                        let (moved, line) = finish_inventory_drag(doc, &data, lx, ly);
                        if let Some(line) = line {
                            push_log(&mut doc.state, line);
                        }
                        if moved {
                            rebuild_doc(ui, doc, project.as_deref(), source.as_ref(), true);
                            return;
                        }
                    }
                }
                MouseKind::Wheel(delta) if delta != 0 => {
                    let step = if delta > 0 { 1 } else { -1 };
                    events.extend(doc.state.run.wheel(lx, ly, step));
                }
                MouseKind::Leave => {
                    events.extend(doc.state.run.pointer_move(-10000, -10000));
                }
                _ => {}
            }
            if start_timer {
                doc.state.arrow_held = true;
                schedule_tick(ui, doc, &key);
            }
            if stop_timer {
                doc.state.arrow_held = false;
                cancel_timers(ui, doc);
            }
            apply_events(&mut doc.state, &data, &events);
            sync_page_lists(&mut doc.state.run, &doc.state.shop_lists);
            rerender(ui, doc, project.as_deref(), source.as_ref());
        }
        TryItMsg::LogSplit { doc: key, event } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let save_height = {
                let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                    return;
                };
                match event.kind {
                    MouseKind::Down(MouseButton::Left) => {
                        let origin_y = ui
                            .widget_rect(doc.log_splitter)
                            .map(|rect| rect.y + event.position.y)
                            .unwrap_or(event.position.y);
                        doc.state.log_dragging = true;
                        doc.state.log_drag_origin_y = origin_y;
                        doc.state.log_height_start = doc.state.log_height;
                        None
                    }
                    MouseKind::Move if doc.state.log_dragging => {
                        let now = ui
                            .widget_rect(doc.log_splitter)
                            .map(|rect| rect.y + event.position.y)
                            .unwrap_or(event.position.y);
                        let delta = now - doc.state.log_drag_origin_y;
                        let max_height = (doc.height - TOOLBAR_HEIGHT - 120).max(MIN_LOG_HEIGHT);
                        let height =
                            (doc.state.log_height_start - delta).clamp(MIN_LOG_HEIGHT, max_height);
                        if height != doc.state.log_height {
                            doc.state.log_height = height;
                            layout(ui, doc, doc.width, doc.height);
                            rerender(ui, doc, project.as_deref(), source.as_ref());
                        }
                        None
                    }
                    MouseKind::Up(_) if doc.state.log_dragging => {
                        doc.state.log_dragging = false;
                        Some(doc.state.log_height)
                    }
                    _ => None,
                }
            };
            if let Some(height) = save_height {
                app.settings.try_it_log_height = Some(height);
                app.save_settings(ui);
            }
        }
        TryItMsg::Key { doc: key, event } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let data = project
                .as_ref()
                .map(|project| game_data(project))
                .unwrap_or_default();
            let focus_back = {
                let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                    return;
                };
                handle_key(
                    ui,
                    &key,
                    doc,
                    &event,
                    &data,
                    project.as_deref(),
                    source.as_ref(),
                )
            };
            if focus_back {
                status::set_message(ui, app.status, "Left the game view");
            }
        }
        TryItMsg::KeyFocused { event } => {
            let Some(index) = app.documents.iter().position(|document| {
                document
                    .gui_try_it
                    .as_ref()
                    .is_some_and(|doc| ui.has_focus(doc.canvas))
            }) else {
                return;
            };
            let key = app.documents[index].key.clone();
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let data = project
                .as_ref()
                .map(|project| game_data(project))
                .unwrap_or_default();
            let focus_back = {
                let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                    return;
                };
                handle_key(
                    ui,
                    &key,
                    doc,
                    &event,
                    &data,
                    project.as_deref(),
                    source.as_ref(),
                )
            };
            if focus_back {
                status::set_message(ui, app.status, "Left the game view");
            }
        }
        TryItMsg::Action { doc: key, action } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            match action {
                TryItAction::Restart => {
                    let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                        return;
                    };
                    cancel_timers(ui, doc);
                    rebuild_doc(ui, doc, project.as_deref(), source.as_ref(), false);
                    let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                        return;
                    };
                    push_log(&mut doc.state, "Restarted".to_owned());
                    sync_log(ui, doc);
                }
                TryItAction::ShowAreas(on) => {
                    if let Some(doc) = app.documents[index].gui_try_it.as_mut() {
                        doc.state.show_areas = on;
                        if ui[doc.show_areas].is_checked() != on {
                            ui[doc.show_areas].set_checked(on);
                        }
                        rerender(ui, doc, project.as_deref(), source.as_ref());
                    }
                }
                TryItAction::ClearLog => {
                    if let Some(doc) = app.documents[index].gui_try_it.as_mut() {
                        doc.state.log.clear();
                        sync_log(ui, doc);
                    }
                }
                TryItAction::OpenScreen => {
                    let Some(project) = project.as_deref() else {
                        return;
                    };
                    let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                        return;
                    };
                    let _ = open_picker(ui, doc, project, None, PickerKind::OpenScreen);
                }
                TryItAction::ToggleSide => {
                    let collapsed = {
                        let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                            return;
                        };
                        doc.state.side_collapsed = !doc.state.side_collapsed;
                        doc.state.side_pref = Some(doc.state.side_collapsed);
                        layout(ui, doc, doc.width, doc.height);
                        rerender(ui, doc, project.as_deref(), source.as_ref());
                        doc.state.side_collapsed
                    };
                    app.settings.try_it_side_collapsed = Some(collapsed);
                    app.save_settings(ui);
                }
                TryItAction::EditScreen => {
                    let (screen, part) = {
                        let Some(doc) = app.documents[index].gui_try_it.as_ref() else {
                            return;
                        };
                        match &doc.state.last_click {
                            Some(click) => (click.screen.clone(), click.element.clone()),
                            None => (doc.screen.clone(), None),
                        }
                    };
                    let key = DocKey::GuiScreen(screen);
                    app.open_document(key.clone(), ui);
                    crate::gui_doc::select_part(app, ui, &key, part);
                }
            }
        }
        TryItMsg::ContentsActivate { doc: key, id } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let Some(project) = project.as_deref() else {
                return;
            };
            let service = app.ref_ui.service();
            let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                return;
            };
            let _ = open_picker(ui, doc, project, service, PickerKind::Row(id));
        }
        TryItMsg::ContentsChange {
            doc: key,
            id,
            value,
        } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                return;
            };
            let mut changed = false;
            match id {
                ID_GOLD => {
                    if let PropValue::Integer(value) = value {
                        doc.state.selection.gold = i64::from(value.max(0));
                        changed = true;
                    }
                }
                ID_GENDER => {
                    if let PropValue::Enum(index) = value {
                        let male = index != 0;
                        if doc.state.selection.look.male != Some(male) {
                            doc.state.selection.look.male = Some(male);
                            doc.state.map_cache = None;
                            changed = true;
                        }
                    }
                }
                ID_HAIR_STYLE => {
                    if let PropValue::Integer(value) = value {
                        let style = i64::from(value.clamp(0, 19));
                        if doc.state.selection.look.hair_style != style {
                            doc.state.selection.look.hair_style = style;
                            doc.state.map_cache = None;
                            changed = true;
                        }
                    }
                }
                ID_HAIR_COLOR => {
                    let index = match value {
                        PropValue::Enum(index) => Some(index as i64),
                        PropValue::Integer(value) => Some(i64::from(value)),
                        _ => None,
                    };
                    if let Some(color) = index.map(|value| value.clamp(0, 9))
                        && doc.state.selection.look.hair_color != color
                    {
                        doc.state.selection.look.hair_color = color;
                        doc.state.map_cache = None;
                        changed = true;
                    }
                }
                ID_SKIN => {
                    let index = match value {
                        PropValue::Enum(index) => Some(index as i64),
                        PropValue::Integer(value) => Some(i64::from(value)),
                        _ => None,
                    };
                    let max_skin = skin_count(source.as_ref()).saturating_sub(1) as i64;
                    if let Some(skin) = index.map(|value| value.clamp(0, max_skin))
                        && doc.state.selection.look.skin != skin
                    {
                        doc.state.selection.look.skin = skin;
                        doc.state.map_cache = None;
                        changed = true;
                    }
                }
                _ => {}
            }
            if changed {
                rebuild_doc(ui, doc, project.as_deref(), source.as_ref(), true);
            }
        }
        TryItMsg::Picked { doc: key, row } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                return;
            };
            finish_pick(ui, doc, project.as_deref(), source.as_ref(), row);
        }
        TryItMsg::PickCancelled { doc: key } => {
            if let Some(doc) = app
                .documents
                .iter_mut()
                .find(|document| document.key == key)
                .and_then(|document| document.gui_try_it.as_mut())
            {
                doc.state.picker_kind = None;
                doc.state.picker_entries.clear();
                doc.state.picker_screens.clear();
                doc.state.picker_names.clear();
            }
        }
        TryItMsg::Tick { doc: key } => {
            let Some(index) = app
                .documents
                .iter()
                .position(|document| document.key == key)
            else {
                return;
            };
            let project = app.open.as_ref().map(|open| open.project.clone());
            let source = app.bitmaps.clone();
            let data = project
                .as_ref()
                .map(|project| game_data(project))
                .unwrap_or_default();
            let Some(doc) = app.documents[index].gui_try_it.as_mut() else {
                return;
            };
            doc.state.timer = None;
            if !doc.state.arrow_held {
                return;
            }
            let events = doc.state.run.tick();
            apply_events(&mut doc.state, &data, &events);
            sync_page_lists(&mut doc.state.run, &doc.state.shop_lists);
            if doc.state.arrow_held {
                schedule_tick(ui, doc, &key);
            }
            rerender(ui, doc, project.as_deref(), source.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::gui::{builtin, builtin_for_preset};

    #[test]
    fn every_action_has_a_sentence_past_tense_line_and_special_keys_exist() {
        let mut keys = BTreeSet::new();
        for (label, data) in [
            ("0.3.29K", builtin()),
            ("0.0.28", builtin_for_preset("0.0.28")),
        ] {
            for (key, action) in &data.actions {
                keys.insert(key.as_str());
                let line = past_tense_action(key, &action.name).unwrap_or_else(|| {
                    panic!(
                        "{label} action {key} {:?} has no past-tense line",
                        action.name
                    )
                });
                assert_ne!(
                    line, action.name,
                    "{label} action {key} fell back to its bare name"
                );
                assert!(
                    line.chars().next().is_some_and(char::is_uppercase),
                    "{label} action {key} line is not a sentence: {line:?}"
                );
                for word in line.split_whitespace().skip(1) {
                    let word = word.trim_matches(|ch: char| !ch.is_alphanumeric());
                    if matches!(word, "Print" | "Screen" | "Scroll" | "Lock" | "Escape") {
                        continue;
                    }
                    assert!(
                        !word.chars().any(char::is_uppercase),
                        "{label} action {key} line keeps a capital in a sentence word: {line:?}"
                    );
                }
            }
        }
        let mut special_keys = BTreeSet::new();
        for (key, line) in SPECIAL_PAST_TENSE {
            assert!(
                special_keys.insert(*key),
                "duplicate special-case key {key}"
            );
            assert!(
                keys.contains(*key),
                "special-case key {key} does not exist in either preset"
            );
            assert!(
                !line.is_empty() && line.chars().next().is_some_and(char::is_uppercase),
                "special-case key {key} line is not a sentence: {line:?}"
            );
        }
    }
}
