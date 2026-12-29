//! The classic component palette beside the screen surface: grouped picture
//! tiles for reusable parts, project parts and row templates from the client's
//! original screens. Items can be clicked then placed, dragged onto the screen,
//! or reached from the keyboard.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use bevel::{
    Canvas, ComboBox, Drawing, GroupBox, Handle, MouseButton, MouseKind, Point, Rect, ScrollBox, Ui,
};
use eostudio_core::gui::{
    self, Condition, ConditionOp, Element, ElementKind, GuiData, GuiEdit, ListFlow, NumericRef,
    Operand, OperandValue, Rect as GuiRect, SavedPart, Screen, ScrollPart, Subject,
};
use eostudio_core::project::Project;

use super::create::default_element;
use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GuiMsg, Msg};
use crate::shell::status;

pub const GROUPS: [&str; 8] = [
    "Buttons",
    "Text",
    "Lists and Slots",
    "Bars and Scroll Bars",
    "Pictures",
    "Areas",
    "Project Parts",
    "Screen Parts",
];
const ITEM_HEIGHT: i32 = 26;
const ICON_SIZE: i32 = 18;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteIcon {
    Button,
    WideButton,
    Label,
    TextBox,
    List,
    ScrollBar,
    Grid,
    Bar,
    Picture,
    Image,
    Area,
    Fill,
    Part,
    Row,
}

#[derive(Debug, Clone)]
pub struct PaletteItem {
    pub key: String,
    pub name: String,
    pub group: usize,
    pub width: i32,
    pub height: i32,
    pub icon: PaletteIcon,
    pub elements: Vec<Element>,
}

#[derive(Debug)]
pub struct PaletteState {
    pub group_box: Handle<GroupBox>,
    pub group_combo: Handle<ComboBox<Msg>>,
    pub scroll: Handle<ScrollBox>,
    pub canvas: Handle<Canvas<Msg>>,
    pub group: usize,
    pub all_items: Vec<PaletteItem>,
    pub visible: Vec<usize>,
    pub selected: Option<usize>,
    pub view_w: i32,
    pub view_h: i32,
    pub canvas_w: i32,
    pub pressed_item: Option<usize>,
    pub drag_start: Option<Point>,
    pub dragging: bool,
    pub tooltips: Arc<Mutex<(i32, Vec<String>)>>,
    pub thumbnails: std::collections::BTreeMap<String, bevel::Image>,
}

impl PaletteState {
    pub fn current_item(&self) -> Option<&PaletteItem> {
        self.selected.and_then(|index| self.all_items.get(index))
    }

    fn row_at(&self, point: Point) -> Option<usize> {
        if point.x < 0 || point.y < 0 || point.x >= self.canvas_w.max(1) {
            return None;
        }
        let column = if point.x >= (self.canvas_w / 2).max(1) {
            1
        } else {
            0
        };
        let row = point.y / ITEM_HEIGHT;
        let visible_row = row * 2 + column;
        self.visible.get(visible_row as usize).copied()
    }
}

fn when_item_visible() -> Vec<Condition> {
    vec![Condition::Test(gui::ConditionTest {
        subject: Subject::Value("item.visible".to_owned()),
        op: ConditionOp::Is(Operand::Literal(OperandValue::Flag(true))),
    })]
}

fn base(id: &str, name: &str, kind: ElementKind, rect: GuiRect) -> Element {
    let mut element = default_element(&GuiData::default(), id, kind, rect);
    element.name = name.to_owned();
    element
}

fn scroll_part(rect: GuiRect, hit: GuiRect, sprite: &str, action: Option<&str>) -> ScrollPart {
    ScrollPart {
        rect,
        hit: Some(hit),
        sprite: sprite.to_owned(),
        action: action.map(str::to_owned),
    }
}

fn builtin_items(data: &GuiData) -> Vec<PaletteItem> {
    let mut items = Vec::new();
    // Buttons
    let mut button = base("button", "Button", ElementKind::Button, [0, 0, 90, 28]);
    button.caption = Some("Button".to_owned());
    button.sprite = Some("game.button-4".to_owned());
    button.hint = Some("hud.inventory-hover".to_owned());
    items.push(PaletteItem {
        key: "builtin.button".to_owned(),
        name: "Button".to_owned(),
        group: 0,
        width: 90,
        height: 28,
        icon: PaletteIcon::Button,
        elements: vec![button],
    });
    let mut cancel = base(
        "cancel-button",
        "Cancel Button",
        ElementKind::Button,
        [0, 0, 90, 28],
    );
    cancel.caption = Some("Cancel".to_owned());
    cancel.sprite = Some("game.button-1".to_owned());
    cancel.hint = Some("hud.inventory-hover".to_owned());
    items.push(PaletteItem {
        key: "builtin.cancel-button".to_owned(),
        name: "Cancel Button".to_owned(),
        group: 0,
        width: 90,
        height: 28,
        icon: PaletteIcon::Button,
        elements: vec![cancel],
    });
    let mut wide = base(
        "wide-button",
        "Wide Button",
        ElementKind::Button,
        [0, 0, 119, 39],
    );
    wide.caption = Some("Wide Button".to_owned());
    wide.sprite = Some("menu.wide-button-0".to_owned());
    wide.hint = Some("hud.inventory-hover".to_owned());
    items.push(PaletteItem {
        key: "builtin.wide-button".to_owned(),
        name: "Wide Button".to_owned(),
        group: 0,
        width: 119,
        height: 39,
        icon: PaletteIcon::WideButton,
        elements: vec![wide],
    });
    // Text
    let mut label = base("label", "Label", ElementKind::Label, [0, 0, 120, 16]);
    label.text = Some("Text".to_owned());
    label.style = Some("dialog".to_owned());
    items.push(PaletteItem {
        key: "builtin.label".to_owned(),
        name: "Label".to_owned(),
        group: 1,
        width: 120,
        height: 16,
        icon: PaletteIcon::Label,
        elements: vec![label],
    });
    let mut title = base("title", "Title", ElementKind::Label, [0, 0, 160, 18]);
    title.text = Some("Title".to_owned());
    title.style = Some("dialog".to_owned());
    title.bold = Some(true);
    items.push(PaletteItem {
        key: "builtin.title".to_owned(),
        name: "Title".to_owned(),
        group: 1,
        width: 160,
        height: 18,
        icon: PaletteIcon::Label,
        elements: vec![title],
    });
    let mut text_box = base("text-box", "Text Box", ElementKind::Edit, [0, 0, 140, 21]);
    text_box.value = Some("game.amount_text".to_owned());
    text_box.style = Some("edits".to_owned());
    text_box.max_length = Some(32);
    text_box.filter = Some(gui::EditFilter::Any);
    text_box.border = true;
    text_box.background = true;
    text_box.lines = Some(1);
    items.push(PaletteItem {
        key: "builtin.text-box".to_owned(),
        name: "Text Box".to_owned(),
        group: 1,
        width: 140,
        height: 21,
        icon: PaletteIcon::TextBox,
        elements: vec![text_box],
    });
    // Lists and Slots
    let mut list_fill = base(
        "list-background",
        "List Background",
        ElementKind::Fill,
        [0, 0, 254, 152],
    );
    list_fill.color = Some("#241a12".to_owned());
    list_fill.alpha = Some(210);
    let mut list = base(
        "list",
        "List with Scroll Bar",
        ElementKind::List,
        [2, 2, 234, 148],
    );
    list.source = Some("shop.items".to_owned());
    list.rows = Some(4);
    list.columns = Some(1);
    list.cell = Some([234, 37]);
    list.flow = Some(ListFlow::Down);
    let mut slot = base(
        "list-slot",
        "Item Slot Frame",
        ElementKind::Image,
        [2, 2, 64, 32],
    );
    slot.parent = Some("list".to_owned());
    slot.sprite = Some("shop.item-slot".to_owned());
    let mut picture = base(
        "list-picture",
        "Item Picture",
        ElementKind::Picture,
        [2, 2, 64, 32],
    );
    picture.parent = Some("list".to_owned());
    picture.value = Some("item.icon".to_owned());
    picture.picture_kind = Some("item-ground".to_owned());
    picture.when = when_item_visible();
    let mut line = base(
        "list-text",
        "Item Name",
        ElementKind::Label,
        [70, 6, 158, 14],
    );
    line.parent = Some("list".to_owned());
    line.text = Some("{item.name|capitalize}".to_owned());
    line.style = Some("dialog".to_owned());
    let mut detail = base(
        "list-detail",
        "Item Price",
        ElementKind::Label,
        [70, 20, 158, 14],
    );
    detail.parent = Some("list".to_owned());
    detail.text = Some("{text:game.Price}: {item.price}".to_owned());
    detail.style = Some("dialog".to_owned());
    let mut scroll = base(
        "list-scroll",
        "List Scroll Bar",
        ElementKind::Scrollbar,
        [238, 2, 16, 148],
    );
    scroll.target = Some("list".to_owned());
    scroll.up = Some(scroll_part(
        [238, 2, 16, 15],
        [238, 2, 16, 16],
        "shop.scroll-up",
        Some("shop.scroll-up"),
    ));
    scroll.down = Some(scroll_part(
        [238, 135, 16, 15],
        [238, 135, 16, 16],
        "shop.scroll-down",
        Some("shop.scroll-down"),
    ));
    scroll.thumb = Some(scroll_part(
        [238, 17, 16, 15],
        [238, 17, 16, 16],
        "shop.scroll-thumb",
        Some("menu.text-thumb-drag"),
    ));
    scroll.travel = Some(103);
    scroll.step = Some(1);
    scroll.repeat = Some(4);
    items.push(PaletteItem {
        key: "builtin.list".to_owned(),
        name: "List with Scroll Bar".to_owned(),
        group: 2,
        width: 254,
        height: 152,
        icon: PaletteIcon::List,
        elements: vec![list_fill, list, slot, picture, line, detail, scroll],
    });
    let mut fill = base(
        "grid-background",
        "Grid Background",
        ElementKind::Fill,
        [0, 0, 156, 104],
    );
    fill.color = Some("#2a2118".to_owned());
    let mut grid_elements = vec![fill];
    for row in 0..4 {
        for col in 0..6 {
            let mut cell = base(
                &format!("slot-cell-{row}-{col}"),
                "Slot Cell",
                ElementKind::Image,
                [col * 26 + 1, row * 26 + 1, 23, 23],
            );
            cell.sprite = Some("iface.slot-highlight-1".to_owned());
            grid_elements.push(cell);
        }
    }
    let mut grid = base(
        "slot-grid",
        "Item Slot Grid",
        ElementKind::List,
        [0, 0, 156, 104],
    );
    grid.source = Some("inventory.items".to_owned());
    grid.rows = Some(4);
    grid.columns = Some(6);
    grid.cell = Some([26, 26]);
    grid.flow = Some(ListFlow::Down);
    grid_elements.push(grid);
    let mut slot_icon = base(
        "slot-icon",
        "Slot Picture",
        ElementKind::Picture,
        [0, 0, 26, 26],
    );
    slot_icon.parent = Some("slot-grid".to_owned());
    slot_icon.value = Some("item.icon".to_owned());
    slot_icon.picture_kind = Some("item-icon".to_owned());
    slot_icon.when = when_item_visible();
    grid_elements.push(slot_icon);
    items.push(PaletteItem {
        key: "builtin.item-grid".to_owned(),
        name: "Item Slot Grid".to_owned(),
        group: 2,
        width: 156,
        height: 104,
        icon: PaletteIcon::Grid,
        elements: grid_elements,
    });
    // Bars and Scroll Bars
    let mut bar_back = base(
        "progress-background",
        "Progress Background",
        ElementKind::Fill,
        [0, 0, 100, 6],
    );
    bar_back.color = Some("#1d140d".to_owned());
    let mut bar = base(
        "progress-bar",
        "Progress Bar",
        ElementKind::Bar,
        [0, 1, 100, 2],
    );
    bar.value = Some("status.health".to_owned());
    bar.max = Some(NumericRef::Value("status.max_health".to_owned()));
    bar.length = Some(100);
    bar.direction = Some(NumericRef::Value("right".to_owned()));
    bar.sprite = Some("panels.boss-health-fill-0".to_owned());
    items.push(PaletteItem {
        key: "builtin.bar".to_owned(),
        name: "Progress Bar".to_owned(),
        group: 3,
        width: 100,
        height: 6,
        icon: PaletteIcon::Bar,
        elements: vec![bar_back, bar],
    });
    let mut scrollbar = base(
        "scroll-bar",
        "Scroll Bar",
        ElementKind::Scrollbar,
        [0, 0, 16, 80],
    );
    scrollbar.up = Some(scroll_part(
        [0, 0, 16, 15],
        [0, 0, 16, 16],
        "menu.text-scroll-up",
        Some("menu.text-scroll-up"),
    ));
    scrollbar.down = Some(scroll_part(
        [0, 65, 16, 15],
        [0, 64, 16, 16],
        "menu.text-scroll-down",
        Some("menu.text-scroll-down"),
    ));
    scrollbar.thumb = Some(scroll_part(
        [0, 15, 16, 15],
        [0, 15, 16, 16],
        "menu.text-scroll-thumb",
        Some("menu.text-thumb-drag"),
    ));
    scrollbar.travel = Some(50);
    scrollbar.step = Some(1);
    scrollbar.repeat = Some(4);
    items.push(PaletteItem {
        key: "builtin.scroll-bar".to_owned(),
        name: "Scroll Bar".to_owned(),
        group: 3,
        width: 16,
        height: 80,
        icon: PaletteIcon::ScrollBar,
        elements: vec![scrollbar],
    });
    // Pictures
    let mut image = base("image", "Image", ElementKind::Image, [0, 0, 32, 31]);
    image.sprite = Some("game.icon-0".to_owned());
    items.push(PaletteItem {
        key: "builtin.image".to_owned(),
        name: "Image".to_owned(),
        group: 4,
        width: 32,
        height: 31,
        icon: PaletteIcon::Image,
        elements: vec![image],
    });
    let mut picture = base(
        "picture",
        "Value Picture",
        ElementKind::Picture,
        [0, 0, 64, 64],
    );
    picture.align = Some(gui::Align::Center);
    items.push(PaletteItem {
        key: "builtin.picture".to_owned(),
        name: "Value Picture".to_owned(),
        group: 4,
        width: 64,
        height: 64,
        icon: PaletteIcon::Picture,
        elements: vec![picture],
    });
    // Areas
    let mut area = base("area", "Click Area", ElementKind::Area, [0, 0, 100, 32]);
    area.drag = None;
    items.push(PaletteItem {
        key: "builtin.area".to_owned(),
        name: "Click Area".to_owned(),
        group: 5,
        width: 100,
        height: 32,
        icon: PaletteIcon::Area,
        elements: vec![area],
    });
    let mut fill = base("fill", "Fill", ElementKind::Fill, [0, 0, 120, 40]);
    fill.color = Some("#3a3a3a".to_owned());
    items.push(PaletteItem {
        key: "builtin.fill".to_owned(),
        name: "Fill".to_owned(),
        group: 5,
        width: 120,
        height: 40,
        icon: PaletteIcon::Fill,
        elements: vec![fill],
    });
    let _ = data;
    items
}

fn singular_word(id: &str, name: &str) -> String {
    let raw = if id.is_empty() {
        name.trim()
    } else {
        id.trim()
    };
    let word = raw
        .rsplit(['-', '_', '.', ' '])
        .next()
        .unwrap_or(raw)
        .trim();
    let singular = if word.len() > 3 && word.ends_with('s') && !word.ends_with("ss") {
        &word[..word.len() - 1]
    } else {
        word
    };
    crate::display::humanize_slug(singular)
}

fn row_templates(data: &GuiData, builtin: &GuiData) -> Vec<PaletteItem> {
    let mut out = Vec::new();
    let mut screens: Vec<&Screen> = builtin.screens.values().collect();
    screens.sort_by_key(|screen| screen.name.to_lowercase());
    for screen in screens {
        let Some(list) = screen.elements.iter().find(|element| {
            element.kind == ElementKind::List
                && screen
                    .elements
                    .iter()
                    .any(|child| child.parent.as_deref() == Some(element.id.as_str()))
        }) else {
            continue;
        };
        let children: Vec<&Element> = screen
            .elements
            .iter()
            .filter(|element| {
                element.parent.as_deref() == Some(list.id.as_str())
                    || element.parent.as_deref().is_some_and(|parent| {
                        screen.elements.iter().any(|candidate| {
                            candidate.id == parent
                                && candidate.parent.as_deref() == Some(list.id.as_str())
                        })
                    })
            })
            .collect();
        if children.is_empty() {
            continue;
        }
        let mut elements = Vec::new();
        for child in children {
            let mut item = child.clone();
            if item.parent.as_deref() == Some(list.id.as_str()) {
                item.parent = None;
            }
            // Keep every element id local and unique inside the template.
            elements.push(item);
        }
        let cell = list
            .cell
            .unwrap_or([list.rect[2].max(1), list.rect[3].max(1)]);
        // Some original rows intentionally reach a few pixels past their cell
        // (focus highlights, tall previews). Normalise the template's own box
        // to the visible union so every placed row stays inside its part box.
        let mut origins: std::collections::BTreeMap<String, [i32; 2]> =
            std::collections::BTreeMap::new();
        let mut boxes: Vec<GuiRect> = Vec::new();
        for element in &elements {
            let [base_x, base_y] = element
                .parent
                .as_deref()
                .and_then(|parent| origins.get(parent).copied())
                .unwrap_or([0, 0]);
            let abs = [base_x + element.rect[0], base_y + element.rect[1]];
            origins.insert(element.id.clone(), abs);
            boxes.push([
                abs[0],
                abs[1],
                element.rect[2].max(1),
                element.rect[3].max(1),
            ]);
        }
        let min_x = boxes.iter().map(|rect| rect[0]).min().unwrap_or(0);
        let min_y = boxes.iter().map(|rect| rect[1]).min().unwrap_or(0);
        let max_x = boxes
            .iter()
            .map(|rect| rect[0] + rect[2])
            .max()
            .unwrap_or(cell[0].max(1));
        let max_y = boxes
            .iter()
            .map(|rect| rect[1] + rect[3])
            .max()
            .unwrap_or(cell[1].max(1));
        let shift_x = -min_x;
        let shift_y = -min_y;
        for element in &mut elements {
            if element.parent.is_none() {
                element.rect[0] += shift_x;
                element.rect[1] += shift_y;
                for hit in [&mut element.hit, &mut element.hover_hit]
                    .into_iter()
                    .flatten()
                {
                    hit[0] += shift_x;
                    hit[1] += shift_y;
                }
            }
        }
        let width = (max_x - min_x).max(1);
        let height = (max_y - min_y).max(1);
        let label = singular_word(&list.id, &list.name);
        let name = format!("{}: {} row", screen.name, label.to_lowercase());
        let key = format!("screen:{}:{}", screen.key, list.id);
        let exists = elements.iter().all(|element| {
            element
                .sprite
                .as_deref()
                .is_none_or(|sprite| data.sprites.contains_key(sprite))
        });
        if !exists {
            continue;
        }
        out.push(PaletteItem {
            key,
            name,
            group: 7,
            width,
            height,
            icon: PaletteIcon::Row,
            elements,
        });
    }
    out
}

fn project_items(data: &GuiData) -> Vec<PaletteItem> {
    let mut out: Vec<PaletteItem> = data
        .parts
        .values()
        .map(|part| PaletteItem {
            key: format!("project:{}", part.key),
            name: part.name.clone(),
            group: 6,
            width: part.width,
            height: part.height,
            icon: PaletteIcon::Part,
            elements: part.elements.clone(),
        })
        .collect();
    out.sort_by_key(|item| item.name.to_lowercase());
    out
}

pub fn build_all(data: &GuiData, builtin: &GuiData) -> Vec<PaletteItem> {
    let mut items = builtin_items(data);
    items.extend(project_items(data));
    items.extend(row_templates(data, builtin));
    items
}

pub fn state(
    group_box: Handle<GroupBox>,
    group_combo: Handle<ComboBox<Msg>>,
    scroll: Handle<ScrollBox>,
    canvas: Handle<Canvas<Msg>>,
    tooltips: Arc<Mutex<(i32, Vec<String>)>>,
) -> PaletteState {
    PaletteState {
        group_box,
        group_combo,
        scroll,
        canvas,
        group: 0,
        all_items: Vec::new(),
        visible: Vec::new(),
        selected: None,
        view_w: 180,
        view_h: 120,
        canvas_w: 180,
        pressed_item: None,
        drag_start: None,
        dragging: false,
        tooltips,
        thumbnails: std::collections::BTreeMap::new(),
    }
}

pub(crate) fn refresh_palette(
    ui: &mut Ui<Msg>,
    doc: &mut super::GuiScreenDoc,
    data: &GuiData,
    builtin: &GuiData,
    project: &Project,
    source: Option<&crate::bitmap_source::AppBitmapSource>,
) {
    let all = build_all(data, builtin);
    let palette = &mut doc.palette;
    if let Some(source) = source {
        let missing: Vec<String> = all
            .iter()
            .filter(|item| {
                item.group == palette.group && !palette.thumbnails.contains_key(&item.key)
            })
            .map(|item| item.key.clone())
            .collect();
        let mut local: Option<GuiData> = None;
        for key in missing {
            let Some(item) = all.iter().find(|item| item.key == key) else {
                continue;
            };
            let local = local.get_or_insert_with(|| data.clone());
            if let Some(image) = super::render::palette_part_image(
                local,
                project,
                source,
                &item.elements,
                item.width,
                item.height,
            ) {
                let thumbnail = fit_thumbnail(&image, ICON_SIZE as u32);
                palette.thumbnails.insert(item.key.clone(), thumbnail);
            }
        }
    }
    let visible_count = all
        .iter()
        .filter(|item| item.group == palette.group)
        .count();
    let rows = visible_count.div_ceil(2).max(1) as i32;
    let canvas_h = rows * ITEM_HEIGHT;
    let vertical = canvas_h > palette.view_h.max(1);
    palette.canvas_w = (palette.view_w - 4 - i32::from(vertical) * 17).max(40);
    let selected_key = palette
        .selected
        .and_then(|index| palette.all_items.get(index))
        .map(|item| item.key.clone());
    palette.all_items = all;
    palette.visible = palette
        .all_items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.group == palette.group)
        .map(|(index, _)| index)
        .collect();
    palette.selected = selected_key
        .and_then(|key| {
            palette
                .all_items
                .iter()
                .position(|item| item.key == key && item.group == palette.group)
        })
        .or_else(|| palette.visible.first().copied());
    ui[palette.group_combo].select(Some(palette.group));
    redraw_palette(ui, doc);
}

fn fit_thumbnail(image: &bevel::Image, size: u32) -> bevel::Image {
    let (width, height) = (image.width().max(1), image.height().max(1));
    let scale = (size as f64 / width as f64).min(size as f64 / height as f64);
    let dw = ((width as f64 * scale).round() as u32).clamp(1, size);
    let dh = ((height as f64 * scale).round() as u32).clamp(2.min(size), size);
    let scaled = bevel::area_downscale(image, dw, dh).unwrap_or_else(|| image.clone());
    let mut canvas = vec![0u8; (size * size * 4) as usize];
    let ox = ((size - dw) / 2) as usize;
    let oy = ((size - dh) / 2) as usize;
    let src = scaled.rgba();
    for y in 0..dh as usize {
        for x in 0..dw as usize {
            let from = (y * dw as usize + x) * 4;
            let to = ((oy + y) * size as usize + (ox + x)) * 4;
            if let (Some(pixel), Some(dest)) = (src.get(from..from + 4), canvas.get_mut(to..to + 4))
            {
                dest.copy_from_slice(pixel);
            }
        }
    }
    bevel::Image::from_rgba(size, size, canvas).expect("thumbnail canvas")
}

fn redraw_palette(ui: &mut Ui<Msg>, doc: &mut super::GuiScreenDoc) {
    let palette = &mut doc.palette;
    let width = palette.canvas_w.max(40);
    let rows = palette.visible.len().div_ceil(2).max(1) as i32;
    let height = rows * ITEM_HEIGHT;
    ui[palette.canvas].set_bounds(0, 0, width, height);
    let scheme = ui.scheme().clone();
    let items: Vec<PaletteItem> = palette
        .visible
        .iter()
        .filter_map(|index| palette.all_items.get(*index).cloned())
        .collect();
    let selected = palette
        .selected
        .and_then(|index| palette.visible.iter().position(|visible| *visible == index));
    let mut tooltip_slots = vec![String::new(); rows as usize * 2];
    for (row, slot) in tooltip_slots.iter_mut().enumerate() {
        if let Some(item) = items.get(row) {
            *slot = item.name.clone();
        }
    }
    if let Ok(mut tooltips) = palette.tooltips.lock() {
        *tooltips = (width, tooltip_slots);
    }
    let cell_w = (width / 2).max(20);
    let text_fit = (cell_w - ICON_SIZE - 10).max(8);
    let labels: Vec<String> = items
        .iter()
        .map(|item| crate::shell::start::fit_text(ui, &item.name, text_fit))
        .collect();
    let thumbnails: Vec<Option<bevel::Image>> = items
        .iter()
        .map(|item| palette.thumbnails.get(&item.key).cloned())
        .collect();
    ui[palette.canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(Rect::new(0, 0, width, height), scheme.window);
        for (index, item) in items.iter().enumerate() {
            let col = (index % 2) as i32;
            let row = (index / 2) as i32;
            let x = col * cell_w;
            let y = row * ITEM_HEIGHT;
            let rect = Rect::new(x, y, cell_w, ITEM_HEIGHT);
            if selected == Some(index) {
                d.fill_rect(rect, scheme.highlight);
                d.frame_rect(rect, scheme.highlight_text);
            }
            let fg = if selected == Some(index) {
                scheme.highlight_text
            } else {
                scheme.window_text
            };
            let icon_at = Point::new(x + 3, y + (ITEM_HEIGHT - ICON_SIZE) / 2);
            if let Some(thumbnail) = &thumbnails[index] {
                d.image(icon_at, thumbnail);
            } else {
                draw_icon(d, item.icon, icon_at, &scheme);
            }
            let text_x = x + ICON_SIZE + 6;
            let text_y = y + (ITEM_HEIGHT - 13) / 2;
            d.text(Point::new(text_x, text_y), labels[index].clone(), fg);
        }
    });
}

fn draw_icon(d: &mut Drawing, icon: PaletteIcon, at: Point, scheme: &bevel::Scheme) {
    let face = scheme.button_face;
    let shadow = scheme.button_shadow;
    let light = scheme.button_highlight;
    let text = scheme.window_text;
    let window = scheme.window;
    let highlight = scheme.highlight;
    let mut frame = |x: i32, y: i32, w: i32, h: i32| {
        d.rectangle(Rect::new(at.x + x, at.y + y, w, h), shadow, window);
        d.line(
            Point::new(at.x + x + 1, at.y + y + 1),
            Point::new(at.x + x + w - 2, at.y + y + 1),
            light,
        );
    };
    match icon {
        PaletteIcon::Button => {
            d.rectangle(Rect::new(at.x, at.y + 4, ICON_SIZE, 11), shadow, face);
            d.line(
                Point::new(at.x + 1, at.y + 5),
                Point::new(at.x + ICON_SIZE - 2, at.y + 5),
                light,
            );
            d.fill_rect(Rect::new(at.x + 5, at.y + 9, 8, 2), text);
        }
        PaletteIcon::WideButton => {
            d.rectangle(Rect::new(at.x, at.y + 5, ICON_SIZE, 9), shadow, face);
            d.fill_rect(Rect::new(at.x + 4, at.y + 9, 10, 2), text);
        }
        PaletteIcon::Label => {
            d.bold_text(Point::new(at.x + 2, at.y + 2), "T", text);
            d.fill_rect(Rect::new(at.x + 10, at.y + 5, 7, 1), shadow);
            d.fill_rect(Rect::new(at.x + 10, at.y + 9, 6, 1), shadow);
            d.fill_rect(Rect::new(at.x + 10, at.y + 13, 5, 1), shadow);
        }
        PaletteIcon::TextBox => {
            frame(0, 4, ICON_SIZE, 11);
            d.fill_rect(Rect::new(at.x + 3, at.y + 6, 1, 7), text);
            d.fill_rect(Rect::new(at.x + 5, at.y + 9, 7, 1), shadow);
        }
        PaletteIcon::List => {
            frame(0, 2, ICON_SIZE, 14);
            for row in 0..3 {
                d.fill_rect(Rect::new(at.x + 3, at.y + 5 + row * 3, 2, 1), shadow);
                d.fill_rect(Rect::new(at.x + 7, at.y + 5 + row * 3, 7, 1), text);
            }
        }
        PaletteIcon::ScrollBar => {
            d.rectangle(Rect::new(at.x + 7, at.y, 6, ICON_SIZE), shadow, face);
            d.fill_rect(Rect::new(at.x + 9, at.y + 3, 2, 2), shadow);
            d.fill_rect(Rect::new(at.x + 8, at.y + 7, 4, 4), highlight);
            d.fill_rect(Rect::new(at.x + 9, at.y + 13, 2, 2), shadow);
        }
        PaletteIcon::Grid => {
            frame(0, 1, ICON_SIZE, ICON_SIZE - 2);
            for row in 0..2 {
                for col in 0..2 {
                    let x = at.x + 3 + col * 6;
                    let y = at.y + 4 + row * 6;
                    d.fill_rect(
                        Rect::new(x, y, 4, 4),
                        if (row + col) % 2 == 0 {
                            highlight
                        } else {
                            shadow
                        },
                    );
                }
            }
        }
        PaletteIcon::Bar => {
            frame(0, 6, ICON_SIZE, 7);
            d.fill_rect(Rect::new(at.x + 2, at.y + 8, 9, 3), highlight);
        }
        PaletteIcon::Picture | PaletteIcon::Image => {
            frame(0, 1, ICON_SIZE, ICON_SIZE - 2);
            d.line(
                Point::new(at.x + 3, at.y + 13),
                Point::new(at.x + 7, at.y + 8),
                shadow,
            );
            d.line(
                Point::new(at.x + 7, at.y + 8),
                Point::new(at.x + 11, at.y + 12),
                shadow,
            );
            d.line(
                Point::new(at.x + 11, at.y + 12),
                Point::new(at.x + 14, at.y + 9),
                shadow,
            );
            d.fill_rect(Rect::new(at.x + 12, at.y + 4, 2, 2), highlight);
        }
        PaletteIcon::Area => {
            let x = at.x;
            let y = at.y + 3;
            let w = ICON_SIZE;
            let h = ICON_SIZE - 6;
            for i in (0..w).step_by(4) {
                d.fill_rect(Rect::new(x + i, y, 2, 1), shadow);
                d.fill_rect(Rect::new(x + i, y + h - 1, 2, 1), shadow);
            }
            for i in (0..h).step_by(4) {
                d.fill_rect(Rect::new(x, y + i, 1, 2), shadow);
                d.fill_rect(Rect::new(x + w - 1, y + i, 1, 2), shadow);
            }
        }
        PaletteIcon::Fill => {
            frame(0, 2, ICON_SIZE, ICON_SIZE - 4);
            d.fill_rect(
                Rect::new(at.x + 2, at.y + 4, ICON_SIZE - 4, ICON_SIZE - 8),
                highlight,
            );
        }
        PaletteIcon::Part => {
            d.rectangle(Rect::new(at.x + 1, at.y + 3, 11, 10), shadow, face);
            d.rectangle(Rect::new(at.x + 6, at.y + 6, 11, 10), shadow, highlight);
        }
        PaletteIcon::Row => {
            frame(0, 3, ICON_SIZE, 12);
            d.fill_rect(Rect::new(at.x + 3, at.y + 6, 4, 4), highlight);
            d.fill_rect(Rect::new(at.x + 9, at.y + 6, 6, 1), text);
            d.fill_rect(Rect::new(at.x + 9, at.y + 10, 4, 1), shadow);
        }
    }
}

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: GuiMsg) {
    match message {
        GuiMsg::PaletteGroup(group) => {
            let Some(doc_key) = app.active_document_key(ui) else {
                return;
            };
            if let Some(document) = app
                .documents
                .iter_mut()
                .find(|document| document.key == doc_key)
                && let Some(doc) = document.gui.as_mut()
            {
                doc.palette.group = group.min(GROUPS.len() - 1);
                doc.palette.selected = None;
                let width = doc.width;
                let height = doc.height;
                super::layout_screen(ui, doc, width, height);
            }
            super::refresh_current(app, ui, &doc_key);
        }
        GuiMsg::PaletteMouse { doc, event } => handle_mouse(app, ui, &doc, event),
        GuiMsg::PaletteKey { doc, event } => handle_key(app, ui, &doc, event),
        GuiMsg::PaletteActivate(item) => {
            let Some(doc) = app.active_document_key(ui) else {
                return;
            };
            if let Some(document) = app
                .documents
                .iter_mut()
                .find(|document| document.key == doc)
                .and_then(|document| document.gui.as_mut())
            {
                if let Some(index) = item
                    && let Some(palette_index) = document.palette.visible.get(index).copied()
                {
                    document.palette.selected = Some(palette_index);
                    if let Some(entry) = document.palette.all_items.get(palette_index) {
                        document.palette.group = entry.group;
                    }
                }
                arm_selected(document, ui);
            }
        }
        _ => {}
    }
}

fn arm_selected(doc: &mut super::GuiScreenDoc, ui: &mut Ui<Msg>) {
    let Some(item) = doc.palette.current_item().cloned() else {
        return;
    };
    ui[doc.surface].set_creation_size(item.width.max(1), item.height.max(1));
    ui[doc.surface].set_creating(true);
}

fn handle_mouse(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: bevel::MouseEvent) {
    let status_bar = app.status;
    let Some(document) = app
        .documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_mut())
    else {
        return;
    };
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            let row = document.palette.row_at(event.position);
            document.palette.pressed_item = row;
            document.palette.drag_start = Some(event.position);
            document.palette.dragging = false;
            if row.is_some() {
                ui.focus(document.palette.canvas);
            }
        }
        MouseKind::Move => {
            if let Some(start) = document.palette.drag_start
                && document.palette.pressed_item.is_some()
                && event.buttons.left
            {
                let dx = (event.position.x - start.x).abs();
                let dy = (event.position.y - start.y).abs();
                if dx + dy > super::palette_drag_threshold() {
                    document.palette.dragging = true;
                }
            }
        }
        MouseKind::Up(MouseButton::Left) => {
            let pressed = document.palette.pressed_item.take();
            let dragging = document.palette.dragging;
            let drag_start = document.palette.drag_start.take();
            document.palette.dragging = false;
            let _ = drag_start;
            let Some(item_index) = pressed else {
                return;
            };
            let Some(item) = document.palette.all_items.get(item_index).cloned() else {
                return;
            };
            if dragging {
                // The pointer position is the absolute desktop point when the capture
                // delivers moves outside the canvas: add the canvas origin.
                let canvas_rect = ui.widget_rect(document.palette.canvas);
                let surface_rect = ui.widget_rect(document.surface);
                let Some(canvas_rect) = canvas_rect else {
                    return;
                };
                let abs = Point::new(
                    canvas_rect.x + event.position.x,
                    canvas_rect.y + event.position.y,
                );
                let Some(surface_rect) = surface_rect else {
                    return;
                };
                let inside_surface = surface_rect.contains(abs);
                if inside_surface {
                    let local = Point::new(abs.x - surface_rect.x, abs.y - surface_rect.y);
                    let logical = ui[document.surface].logical_point_at(local);
                    let origin = ui[document.surface].form_client_origin();
                    let rel = Point::new(
                        logical.x - origin.x - document.surface_origin_x,
                        logical.y - origin.y - document.surface_origin_y,
                    );
                    let rect = [rel.x, rel.y, item.width.max(1), item.height.max(1)];
                    let doc_key = key.clone();
                    place_item(app, ui, &doc_key, &item, rect, false);
                }
                return;
            }
            document.palette.group = item.group;
            document.palette.selected = Some(item_index);
            redraw_palette(ui, document);
            let rect = Rect::new(0, 0, item.width.max(1), item.height.max(1));
            ui[document.surface].set_creating(true);
            ui[document.surface].set_creation_size(rect.width, rect.height);
            status::set_message(
                ui,
                status_bar,
                format!("Click or drag on the screen to place {}", item.name),
            );
        }
        _ => {}
    }
}

fn handle_key(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: bevel::KeyEvent) {
    if !event.pressed {
        return;
    }
    let status_bar = app.status;
    let Some(document) = app
        .documents
        .iter_mut()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui.as_mut())
    else {
        return;
    };
    let visible_len = document.palette.visible.len();
    if visible_len == 0 {
        return;
    }
    let current_pos = document
        .palette
        .selected
        .and_then(|selected| {
            document
                .palette
                .visible
                .iter()
                .position(|visible| *visible == selected)
        })
        .unwrap_or(0);
    let next = match event.key {
        bevel::Key::Left => current_pos.saturating_sub(1),
        bevel::Key::Right => (current_pos + 1).min(visible_len - 1),
        bevel::Key::Up => current_pos.saturating_sub(2),
        bevel::Key::Down => (current_pos + 2).min(visible_len - 1),
        bevel::Key::Home => 0,
        bevel::Key::End => visible_len - 1,
        bevel::Key::Enter | bevel::Key::Space => {
            document.palette.selected = document.palette.visible.get(current_pos).copied();
            if let Some(item) = document.palette.current_item().cloned() {
                ui[document.surface].set_creation_size(item.width.max(1), item.height.max(1));
                ui[document.surface].set_creating(true);
                status::set_message(
                    ui,
                    status_bar,
                    format!("Click or drag on the screen to place {}", item.name),
                );
            }
            redraw_palette(ui, document);
            return;
        }
        _ => return,
    };
    document.palette.selected = document.palette.visible.get(next).copied();
    redraw_palette(ui, document);
}

fn scale_rect(rect: GuiRect, sx_num: i32, sy_num: i32, orig_w: i32, orig_h: i32) -> GuiRect {
    let sx =
        |v: i32| ((v as i64 * sx_num as i64 + (orig_w / 2) as i64) / orig_w.max(1) as i64) as i32;
    let sy =
        |v: i32| ((v as i64 * sy_num as i64 + (orig_h / 2) as i64) / orig_h.max(1) as i64) as i32;
    [
        sx(rect[0]),
        sy(rect[1]),
        sx(rect[2]).max(1),
        sy(rect[3]).max(1),
    ]
}

fn transform_part_rect(
    rect: GuiRect,
    offset_x: i32,
    offset_y: i32,
    scale: Option<(i32, i32, i32, i32)>,
) -> GuiRect {
    let rect = match scale {
        Some((sx, sy, orig_w, orig_h)) => scale_rect(rect, sx, sy, orig_w, orig_h),
        None => rect,
    };
    [
        rect[0] + offset_x,
        rect[1] + offset_y,
        rect[2].max(1),
        rect[3].max(1),
    ]
}

fn transform_scroll_part(
    part: &mut ScrollPart,
    offset_x: i32,
    offset_y: i32,
    scale: Option<(i32, i32, i32, i32)>,
) {
    part.rect = transform_part_rect(part.rect, offset_x, offset_y, scale);
    part.hit = part
        .hit
        .map(|hit| transform_part_rect(hit, offset_x, offset_y, scale));
}

fn transform_knob(
    knob: &mut gui::SliderKnob,
    offset_x: i32,
    offset_y: i32,
    scale: Option<(i32, i32, i32, i32)>,
) {
    knob.rect = transform_part_rect(knob.rect, offset_x, offset_y, scale);
    knob.hit = knob
        .hit
        .map(|hit| transform_part_rect(hit, offset_x, offset_y, scale));
}

pub(crate) fn place_item(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    item: &PaletteItem,
    rect: GuiRect,
    clicked: bool,
) {
    let DocKey::GuiScreen(screen_key) = key else {
        return;
    };
    let (edits, new_ids) = {
        let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let data = project.gui_data();
        let Some(screen) = data.screens.get(screen_key).cloned() else {
            return;
        };
        let target_w = if clicked {
            item.width.max(1)
        } else {
            rect[2].max(1)
        };
        let target_h = if clicked {
            item.height.max(1)
        } else {
            rect[3].max(1)
        };
        let mut working = screen.clone();
        let mut id_map: std::collections::BTreeMap<String, String> =
            std::collections::BTreeMap::new();
        for element in &item.elements {
            id_map.insert(
                element.id.clone(),
                super::unique_element_id(&working, &element.id),
            );
        }
        let mut edits = Vec::new();
        let mut new_ids = Vec::new();
        for (index, element) in (working.elements.len()..).zip(item.elements.iter()) {
            let new_id = id_map
                .get(&element.id)
                .cloned()
                .unwrap_or_else(|| element.id.clone());
            let mut copy = element.clone();
            copy.id = new_id.clone();
            let scaled = if clicked {
                element.rect
            } else {
                scale_rect(
                    element.rect,
                    target_w,
                    target_h,
                    item.width.max(1),
                    item.height.max(1),
                )
            };
            let parent_in_part = element
                .parent
                .as_deref()
                .is_some_and(|parent| id_map.contains_key(parent));
            let (offset_x, offset_y) = if parent_in_part {
                (0, 0)
            } else {
                (rect[0], rect[1])
            };
            copy.rect = [
                offset_x + scaled[0],
                offset_y + scaled[1],
                scaled[2].max(1),
                scaled[3].max(1),
            ];
            if let Some(hit) = element.hit {
                let hit = if clicked {
                    hit
                } else {
                    scale_rect(
                        hit,
                        target_w,
                        target_h,
                        item.width.max(1),
                        item.height.max(1),
                    )
                };
                copy.hit = Some([
                    offset_x + hit[0],
                    offset_y + hit[1],
                    hit[2].max(1),
                    hit[3].max(1),
                ]);
            }
            if let Some(hit) = element.hover_hit {
                let hit = if clicked {
                    hit
                } else {
                    scale_rect(
                        hit,
                        target_w,
                        target_h,
                        item.width.max(1),
                        item.height.max(1),
                    )
                };
                copy.hover_hit = Some([
                    offset_x + hit[0],
                    offset_y + hit[1],
                    hit[2].max(1),
                    hit[3].max(1),
                ]);
            }
            copy.parent = element
                .parent
                .as_deref()
                .and_then(|parent| id_map.get(parent).cloned());
            let scale =
                (!clicked).then_some((target_w, target_h, item.width.max(1), item.height.max(1)));
            if let Some(part) = copy.up.as_mut() {
                transform_scroll_part(part, offset_x, offset_y, scale);
            }
            if let Some(part) = copy.down.as_mut() {
                transform_scroll_part(part, offset_x, offset_y, scale);
            }
            if let Some(part) = copy.thumb.as_mut() {
                transform_scroll_part(part, offset_x, offset_y, scale);
            }
            if let Some(part) = copy.knob.as_mut() {
                transform_knob(part, offset_x, offset_y, scale);
            }
            if let Some(target) = &element.target
                && let Some(mapped) = id_map.get(target)
            {
                copy.target = Some(mapped.clone());
            }
            if let Some(travel) = element.travel {
                copy.travel = Some(travel);
            }
            for case in &mut copy.cases {
                if let Some(Some(parent)) = &case.fields.parent {
                    case.fields.parent = Some(
                        id_map
                            .get(parent)
                            .cloned()
                            .or_else(|| element.parent.clone()),
                    );
                }
            }
            working.elements.push(copy.clone());
            edits.push(GuiEdit::AddElement {
                screen: screen_key.clone(),
                index,
                element: copy,
            });
            if element.parent.is_none()
                || !id_map.contains_key(element.parent.as_deref().unwrap_or(""))
            {
                new_ids.push(new_id);
            }
        }
        (edits, new_ids)
    };
    if edits.is_empty() {
        return;
    }
    if let Some(document) = app
        .documents
        .iter_mut()
        .find(|document| &document.key == key)
        && let Some(doc) = document.gui.as_mut()
    {
        doc.selected = new_ids.clone();
        doc.primary = new_ids.last().cloned();
        ui[doc.surface].set_creating(false);
    }
    if let Err(error) = super::apply_gui_edits(
        app,
        ui,
        key,
        &format!("Add {}", item.name),
        edits,
        Vec::new(),
        true,
    ) {
        status::set_message(ui, app.status, error);
    } else {
        status::set_message(ui, app.status, format!("Added {}", item.name));
    }
}

pub(crate) fn save_part_from_selection(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    part_name: &str,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let DocKey::GuiScreen(screen_key) = doc_key else {
        return;
    };
    let selected = app
        .documents
        .iter()
        .find(|document| &document.key == doc_key)
        .and_then(|document| document.gui.as_ref())
        .map(|doc| doc.selected.clone())
        .unwrap_or_default();
    if selected.is_empty() {
        status::set_message(ui, app.status, "Select one or more parts first");
        return;
    }
    let data = project.gui_data();
    let Some(screen) = data.screens.get(screen_key) else {
        return;
    };
    let selected_set: BTreeSet<String> = selected.iter().cloned().collect();
    let mut included: Vec<Element> = screen
        .elements
        .iter()
        .filter(|element| {
            selected_set.contains(&element.id)
                || element
                    .parent
                    .as_deref()
                    .is_some_and(|parent| selected_set.contains(parent))
        })
        .cloned()
        .collect();
    if included.is_empty() {
        return;
    }
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for element in &included {
        let (ox, oy) = if element
            .parent
            .as_deref()
            .is_some_and(|parent| included.iter().any(|candidate| candidate.id == parent))
        {
            parent_offset(&included, element)
        } else {
            (0, 0)
        };
        min_x = min_x.min(ox + element.rect[0]);
        min_y = min_y.min(oy + element.rect[1]);
        max_x = max_x.max(ox + element.rect[0] + element.rect[2]);
        max_y = max_y.max(oy + element.rect[1] + element.rect[3]);
    }
    let width = (max_x - min_x).max(1);
    let height = (max_y - min_y).max(1);
    let included_ids: BTreeSet<String> =
        included.iter().map(|element| element.id.clone()).collect();
    let offsets: Vec<(i32, i32)> = included
        .iter()
        .map(|element| parent_offset(&included, element))
        .collect();
    for (index, element) in included.iter_mut().enumerate() {
        let (ox, oy) = offsets[index];
        let parent_included = element
            .parent
            .as_deref()
            .is_some_and(|parent| included_ids.contains(parent));
        if parent_included {
            // Keep child coordinates relative to its included parent; the parent
            // itself is shifted by min_x/min_y.
        } else {
            element.rect[0] = ox + element.rect[0] - min_x;
            element.rect[1] = oy + element.rect[1] - min_y;
            if element.parent.is_some() {
                element.parent = None;
            }
        }
    }
    let key =
        super::create::unique_custom_key("part", part_name, |key| data.parts.contains_key(key));
    let part = SavedPart {
        key: key.clone(),
        name: part_name.trim().to_owned(),
        group: "Project Parts".to_owned(),
        width,
        height,
        elements: included,
    };
    let mut new_data = data.clone();
    new_data.parts.insert(key.clone(), part);
    let after = eostudio_core::gui::write::write_parts(
        &new_data.parts.values().cloned().collect::<Vec<_>>(),
    );
    let before = project.gui.file_toml("parts.toml");
    let applied = app
        .edit_project(|project, _refs| -> Result<(), String> {
            project
                .set_gui_file("parts.toml", &after)
                .map_err(|error| error.to_string())
        })
        .map(|result| result.is_ok())
        .unwrap_or(false);
    if !applied {
        status::set_message(ui, app.status, "Could not save the part");
        return;
    }
    super::record_history_and_refresh(
        app,
        ui,
        doc_key,
        "Save Selection as Part",
        vec![super::GuiFileChange {
            relative: "parts.toml".to_owned(),
            before,
            after: Some(after),
        }],
        false,
    );
    status::set_message(
        ui,
        app.status,
        format!("Saved {} as a project part", part_name.trim()),
    );
}

fn parent_offset(elements: &[Element], element: &Element) -> (i32, i32) {
    let mut offset = (0, 0);
    let mut cursor = element.parent.as_deref();
    let mut guard = 0;
    while let Some(parent_id) = cursor {
        guard += 1;
        if guard > 16 {
            break;
        }
        let Some(parent) = elements.iter().find(|candidate| candidate.id == parent_id) else {
            break;
        };
        offset.0 += parent.rect[0];
        offset.1 += parent.rect[1];
        cursor = parent.parent.as_deref();
    }
    offset
}
