//! New Screen, Rename Screen, screen duplication/deletion and the in-use
//! confirmation prompt shared by screen, picture, value and action deletion.

use std::collections::BTreeMap;

use bevel::{
    BorderStyle, Button, ComboBox, Edit, FormId, GroupBox, Handle, Image, ImageList, Label,
    ListItem, ListView, ListViewStyle, ModalResult, RadioButton, SpinEdit, Ui,
};
use eostudio_core::gui::{
    self, ActionDef, DragKind, Element, ElementKind, GuiData, GuiValue, Preview, Rect, Screen,
    ScreenKind, ValueDef, ValueType,
};
use eostudio_core::project::Project;
use eostudio_render::BitmapSource;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::msg::{GuiMsg, Msg, ScreenDialogMsg};
use crate::shell::status;

use super::GuiFileChange;

const KIND_LABELS: [&str; 5] = ["Window", "Box", "Panel", "Popup", "Full Screen"];

fn kind_from_index(index: usize) -> ScreenKind {
    match index {
        0 => ScreenKind::Window,
        1 => ScreenKind::Box,
        2 => ScreenKind::Panel,
        3 => ScreenKind::Popup,
        _ => ScreenKind::Screen,
    }
}

pub(crate) const ANY_SIZE_WINDOW_KEY: &str = "window.any-size";
pub(crate) const ANY_SIZE_WINDOW_NAME: &str = "Any Size Window";
pub(crate) const ANY_SIZE_DEFAULT_WIDTH: i32 = 340;
pub(crate) const ANY_SIZE_DEFAULT_HEIGHT: i32 = 220;

/// One ready frame in the New Screen dialog: a client screen background picture.
#[derive(Debug, Clone)]
pub struct FrameChoice {
    pub sprite: String,
    pub name: String,
    pub width: i32,
    pub height: i32,
}

fn is_any_size_frame(frame: &FrameChoice) -> bool {
    frame.sprite == ANY_SIZE_WINDOW_KEY
}

pub(crate) fn ready_frames(data: &GuiData) -> Vec<FrameChoice> {
    let mut by_sprite: std::collections::BTreeMap<String, Vec<(&Screen, [i32; 4])>> =
        std::collections::BTreeMap::new();
    for screen in data.screens.values() {
        for element in &screen.elements {
            if element.kind != ElementKind::Image {
                continue;
            }
            let Some(sprite_key) = element.sprite.as_deref() else {
                continue;
            };
            let full_size = element.rect[2] == screen.rect[2] && element.rect[3] == screen.rect[3];
            if !(element.id == "background" || full_size)
                || element.rect[2] < 80
                || element.rect[3] < 40
                || !data.sprites.contains_key(sprite_key)
            {
                continue;
            }
            by_sprite
                .entry(sprite_key.to_owned())
                .or_default()
                .push((screen, element.rect));
        }
    }
    let mut frames: Vec<(String, String, &Screen, [i32; 4])> = Vec::new();
    for (sprite_key, owners) in by_sprite {
        let prefix = sprite_key.split('.').next().unwrap_or("");
        let owner = owners
            .iter()
            .find(|(screen, _)| screen.key == prefix)
            .or_else(|| owners.first())
            .expect("owners exist");
        let label = frame_screen_label(owner.0);
        frames.push((sprite_key, label, owner.0, owner.1));
    }
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (_, label, _, _) in &frames {
        *counts.entry(label.to_lowercase()).or_default() += 1;
    }
    let mut out: Vec<FrameChoice> = frames
        .into_iter()
        .map(|(sprite_key, label, screen, rect)| {
            let name = if counts.get(&label.to_lowercase()).copied().unwrap_or(0) > 1 {
                crate::display::title_case_label(&screen.key.replace(['-', '_'], " "))
            } else {
                label
            };
            FrameChoice {
                sprite: sprite_key,
                name,
                width: rect[2],
                height: rect[3],
            }
        })
        .collect();
    out.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| left.sprite.cmp(&right.sprite))
    });
    let mut unique = std::collections::BTreeSet::new();
    for frame in &mut out {
        if !unique.insert(frame.name.to_lowercase()) {
            let base =
                crate::display::title_case_label(&frame.sprite.replace(['.', '-', '_'], " "));
            frame.name = base.clone();
            let mut index = 2;
            while !unique.insert(frame.name.to_lowercase()) {
                frame.name = format!("{base} {index}");
                index += 1;
            }
        }
    }
    if data.sprites.contains_key(ANY_SIZE_WINDOW_KEY) {
        out.retain(|frame| !is_any_size_frame(frame));
        out.insert(
            0,
            FrameChoice {
                sprite: ANY_SIZE_WINDOW_KEY.to_owned(),
                name: ANY_SIZE_WINDOW_NAME.to_owned(),
                width: ANY_SIZE_DEFAULT_WIDTH,
                height: ANY_SIZE_DEFAULT_HEIGHT,
            },
        );
    }
    out
}

fn frame_screen_label(screen: &Screen) -> String {
    let name = screen.name.trim();
    if name.split_whitespace().count() <= 1 {
        let suffix = match screen.kind {
            ScreenKind::Window => Some("Window"),
            ScreenKind::Box | ScreenKind::Popup => Some("Box"),
            ScreenKind::Panel => Some("Panel"),
            ScreenKind::Screen => Some("Screen"),
            ScreenKind::Overlay => None,
        };
        if let Some(suffix) = suffix
            && !name.eq_ignore_ascii_case(suffix)
        {
            return format!("{name} {suffix}");
        }
    }
    name.to_owned()
}

fn unique_screen_key(data: &GuiData, name: &str) -> String {
    let mut stem = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect::<String>();
    while stem.contains("--") {
        stem = stem.replace("--", "-");
    }
    let stem = stem.trim_matches('-');
    let base = if stem.is_empty() {
        "new-screen".to_owned()
    } else {
        stem.to_owned()
    };
    if !data.screens.contains_key(&base) {
        return base;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{base}-{index}");
        if !data.screens.contains_key(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn next_layer(data: &GuiData) -> i32 {
    data.screens
        .values()
        .map(|screen| screen.layer)
        .max()
        .unwrap_or(0)
        + 1
}

fn replace_local(value: &mut String, old: &str, new: &str) {
    if value == old {
        *value = new.to_owned();
    }
}

fn rewrite_condition_keys(condition: &mut gui::Condition, old_key: &str, new_key: &str) {
    match condition {
        gui::Condition::All(items) | gui::Condition::Any(items) => {
            for item in items {
                rewrite_condition_keys(item, old_key, new_key);
            }
        }
        gui::Condition::Test(test) => {
            if let gui::Subject::Value(key) = &mut test.subject {
                replace_local(key, old_key, new_key);
            }
            let rewrite = |operand: &mut gui::Operand| {
                if let gui::Operand::Value(key) = operand {
                    replace_local(key, old_key, new_key);
                }
            };
            match &mut test.op {
                gui::ConditionOp::Is(operand)
                | gui::ConditionOp::Not(operand)
                | gui::ConditionOp::MoreThan(operand)
                | gui::ConditionOp::LessThan(operand) => rewrite(operand),
                gui::ConditionOp::Empty(_) => {}
            }
        }
    }
}

fn rewrite_screen_local_keys(screen: &mut Screen, old: &str, new: &str) {
    let pairs = [
        (format!("{old}.page"), format!("{new}.page")),
        (format!("{old}.scroll"), format!("{new}.scroll")),
    ];
    for (from, to) in &pairs {
        for condition in &mut screen.when {
            rewrite_condition_keys(condition, from, to);
        }
        for layout in &mut screen.layouts {
            for condition in &mut layout.when {
                rewrite_condition_keys(condition, from, to);
            }
        }
        for element in &mut screen.elements {
            for condition in &mut element.when {
                rewrite_condition_keys(condition, from, to);
            }
            for case in &mut element.cases {
                for condition in &mut case.when {
                    rewrite_condition_keys(condition, from, to);
                }
            }
            for slot in [
                element.source.as_mut(),
                element.value.as_mut(),
                element.offset.as_mut(),
                element.sprite_value.as_mut(),
                element.color_value.as_mut(),
                element.style_value.as_mut(),
                element.alpha_value.as_mut(),
            ]
            .into_iter()
            .flatten()
            {
                replace_local(slot, from, to);
            }
            for slot in [
                &mut element.min,
                &mut element.max,
                &mut element.frame,
                &mut element.direction,
            ]
            .into_iter()
            .flatten()
            {
                if let gui::NumericRef::Value(key) = slot {
                    replace_local(key, from, to);
                }
            }
            for case in &mut element.cases {
                for slot in [
                    case.fields.source.as_mut(),
                    case.fields.value.as_mut(),
                    case.fields.offset.as_mut(),
                    case.fields.sprite_value.as_mut(),
                    case.fields.color_value.as_mut(),
                    case.fields.style_value.as_mut(),
                    case.fields.alpha_value.as_mut(),
                ]
                .into_iter()
                .flatten()
                {
                    replace_local(slot, from, to);
                }
                for slot in [
                    &mut case.fields.min,
                    &mut case.fields.max,
                    &mut case.fields.frame,
                    &mut case.fields.direction,
                ]
                .into_iter()
                .flatten()
                {
                    if let gui::NumericRef::Value(key) = slot {
                        replace_local(key, from, to);
                    }
                }
            }
        }
        for preview in &mut screen.previews {
            for open in &mut preview.open {
                if open == old {
                    *open = new.to_owned();
                }
            }
            if let Some(value) = preview.values.remove(from) {
                preview.values.insert(to.clone(), value);
            }
        }
    }
}

fn local_copy_values(
    data: &GuiData,
    source_key: &str,
    new_key: &str,
    new_name: &str,
) -> Vec<(String, ValueDef)> {
    let mut out = Vec::new();
    for suffix in ["page", "scroll"] {
        let from = format!("{source_key}.{suffix}");
        let Some(source) = data.values.get(&from) else {
            continue;
        };
        let to = format!("{new_key}.{suffix}");
        if data.values.contains_key(&to) {
            continue;
        }
        let mut value = source.clone();
        value.key = to.clone();
        value.name = format!("{new_name} {suffix}");
        out.push((to, value));
    }
    out
}

fn screen_from_frame(
    data: &GuiData,
    key: String,
    name: String,
    kind: ScreenKind,
    frame: &FrameChoice,
    size: Option<(i32, i32)>,
) -> Screen {
    let (frame_w, frame_h) = size.unwrap_or((frame.width, frame.height));
    let (x, y, w, h) = if kind == ScreenKind::Screen {
        (0, 0, frame_w, frame_h)
    } else {
        (
            ((640 - frame_w) / 2).max(0),
            ((480 - frame_h) / 2).max(0),
            frame_w,
            frame_h,
        )
    };
    let background = Element {
        id: "background".to_owned(),
        name: frame.name.clone(),
        kind: ElementKind::Image,
        rect: [0, 0, w, h],
        drag: (kind == ScreenKind::Window).then_some(DragKind::Window),
        sprite: Some(frame.sprite.clone()),
        ..default_element(data, "background", ElementKind::Image, [0, 0, w, h])
    };
    Screen {
        key: key.clone(),
        name,
        kind,
        rect: [x, y, w, h],
        draggable: (kind == ScreenKind::Window).then_some([0, 0, (w - 30).max(1), 20]),
        layer: next_layer(data),
        wheel: true,
        behind: Vec::new(),
        closes: Vec::new(),
        pages: Vec::new(),
        when: Vec::new(),
        follow: None,
        layouts: Vec::new(),
        elements: vec![background],
        previews: Vec::new(),
    }
}

fn screen_from_empty(key: String, name: String, kind: ScreenKind, layer: i32) -> Screen {
    let (w, h) = if kind == ScreenKind::Screen {
        (640, 480)
    } else {
        (320, 220)
    };
    Screen {
        key,
        name,
        kind,
        rect: [0, 0, w, h],
        draggable: (kind == ScreenKind::Window).then_some([0, 0, (w - 40).max(1), 20]),
        layer,
        wheel: true,
        behind: Vec::new(),
        closes: Vec::new(),
        pages: Vec::new(),
        when: Vec::new(),
        follow: None,
        layouts: Vec::new(),
        elements: Vec::new(),
        previews: Vec::new(),
    }
}

fn screen_from_copy(
    source: &Screen,
    key: String,
    name: String,
    kind: ScreenKind,
    layer: i32,
) -> Screen {
    let old_key = source.key.clone();
    let mut copy = source.clone();
    copy.key = key.clone();
    copy.name = name;
    copy.kind = kind;
    copy.layer = layer;
    rewrite_screen_local_keys(&mut copy, &old_key, &key);
    // Add a preview named Sample that opens the new screen.
    copy.previews.insert(
        0,
        Preview {
            name: "Sample".to_owned(),
            main: false,
            hover: None,
            hovers: Vec::new(),
            pressed: None,
            focused: None,
            open: vec![key],
            values: BTreeMap::new(),
        },
    );
    copy
}

/// The Save Selection as Part name dialog.
pub struct GuiPartDialog {
    pub form: FormId,
    pub doc: DocKey,
    pub name: String,
    pub validation: bevel::Handle<Label>,
    pub ok: bevel::Handle<Button<Msg>>,
}

/// A blank element filled in by the palette and saved-part templates.
pub(crate) fn default_element(data: &GuiData, id: &str, kind: ElementKind, rect: Rect) -> Element {
    let _ = data;
    Element {
        id: id.to_owned(),
        name: id.to_owned(),
        kind,
        parent: None,
        hidden: false,
        in_front: false,
        rect,
        hit: None,
        hover_hit: None,
        hit_shape: None,
        when: Vec::new(),
        shift: Vec::new(),
        action: None,
        right_action: None,
        double_action: None,
        hint: None,
        tooltip: None,
        sound: None,
        drag: None,
        drop: Vec::new(),
        accept: Vec::new(),
        anchor: None,
        clip: None,
        follow: None,
        sprite: None,
        sprite_value: None,
        state: None,
        frame: None,
        alpha: None,
        alpha_value: None,
        tile: false,
        color: None,
        color_value: None,
        caption: None,
        text: None,
        style: None,
        style_value: None,
        width: None,
        height: None,
        underline: None,
        bold: None,
        size: None,
        align: None,
        picture_kind: None,
        wrap: None,
        line_height: None,
        max_lines: None,
        value: None,
        max_length: None,
        filter: None,
        letter_case: None,
        password: false,
        multiline: false,
        editable: None,
        lines: None,
        look: None,
        border: false,
        background: false,
        strength: false,
        spaces: None,
        min: None,
        max: None,
        source: None,
        rows: None,
        columns: None,
        cell: None,
        flow: None,
        span: None,
        cell_height: None,
        grow: false,
        places: None,
        target: None,
        position: None,
        up: None,
        down: None,
        thumb: None,
        travel: None,
        step: None,
        repeat: None,
        offset: None,
        knob: None,
        bar_background: None,
        bar_colors: Vec::new(),
        segments: None,
        length: None,
        direction: None,
        pose: None,
        special: None,
        settings: None,
        cases: Vec::new(),
    }
}

/// The New Screen or Rename Screen modal dialog.
#[allow(clippy::large_enum_variant)]
pub enum GuiScreenDialog {
    New(NewScreenDialog),
    Rename(RenameScreenDialog),
}

pub struct NewScreenDialog {
    pub form: FormId,
    pub name: String,
    pub kind: usize,
    pub start: usize,
    pub frames: Vec<FrameChoice>,
    pub screens: Vec<(String, String, String)>,
    pub frame_selected: Option<usize>,
    pub screen_selected: Option<usize>,
    pub kind_combo: Handle<ComboBox<Msg>>,
    pub radios: [Handle<RadioButton<Msg>>; 3],
    pub empty_hint: Handle<Label>,
    pub frame_list: Handle<ListView<Msg>>,
    pub screen_list: Handle<ListView<Msg>>,
    pub width: i32,
    pub height: i32,
    pub width_label: Handle<Label>,
    pub height_label: Handle<Label>,
    pub width_spin: Handle<SpinEdit<Msg>>,
    pub height_spin: Handle<SpinEdit<Msg>>,
    pub size_hint: Handle<Label>,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub frame_images: ImageList,
}

pub struct RenameScreenDialog {
    pub form: FormId,
    pub screen_key: String,
    pub name: String,
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
}

fn frame_thumb(data: &GuiData, source: Option<&AppBitmapSource>, frame: &FrameChoice) -> Image {
    let blank = Image::from_rgba(48, 48, vec![0u8; 48 * 48 * 4]).expect("blank thumbnail");
    let Some(sprite) = data.sprites.get(&frame.sprite) else {
        return blank;
    };
    let Some(source) = source else {
        return blank;
    };
    let Some(bitmap) = source.pixels(eostudio_render::BitmapRef::new(
        sprite.file.min(u16::MAX as u32) as u16,
        sprite.graphic,
    )) else {
        return blank;
    };
    super::picker::make_thumbnail(&bitmap, sprite.rect, sprite.transparent)
}

pub(crate) fn open_new_screen(app: &mut App, ui: &mut Ui<Msg>, source: Option<&AppBitmapSource>) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let frames = ready_frames(&data);
    let mut screens: Vec<(String, String, String)> = data
        .screens
        .values()
        .map(|screen| {
            let kind = match screen.kind {
                ScreenKind::Screen => "Full Screen",
                ScreenKind::Panel => "Panel",
                ScreenKind::Window => "Window",
                ScreenKind::Box => "Box",
                ScreenKind::Popup => "Popup",
                ScreenKind::Overlay => "Overlay",
            };
            (screen.key.clone(), screen.name.clone(), kind.to_owned())
        })
        .collect();
    screens.sort_by_key(|(_, name, _)| name.to_lowercase());
    let width = 640;
    let height = 560;
    let mut form = ui
        .form()
        .caption("New Screen")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Closed(result))));
    form.add(
        Label::new("Create a new interface screen.")
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    form.add(Label::new("&Name:").bounds(12, 44, 46, 14));
    let name = "New Window".to_owned();
    let name_edit = form.add(
        Edit::new(&name)
            .accessible_name("Screen name")
            .max_length(64)
            .bounds(64, 40, 344, 21)
            .on_change(|text| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(text)))),
    );
    form.add(Label::new("&Kind:").bounds(430, 44, 40, 14));
    let kind_combo = form.add(
        ComboBox::new()
            .accessible_name("Screen kind")
            .items(KIND_LABELS.to_vec())
            .bounds(474, 40, 154, 21)
            .on_change(|row| {
                Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Kind(
                    row.unwrap_or(0),
                )))
            }),
    );
    let width_label = form.add(Label::new("&Width:").visible(false).bounds(12, 76, 50, 14));
    let width_spin = form.add(
        SpinEdit::new()
            .range(40, 2000)
            .value(ANY_SIZE_DEFAULT_WIDTH)
            .accessible_name("Screen width")
            .visible(false)
            .bounds(64, 72, 72, 21)
            .on_change(|value| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Width(value)))),
    );
    let height_label = form.add(
        Label::new("&Height:")
            .visible(false)
            .bounds(152, 76, 54, 14),
    );
    let height_spin = form.add(
        SpinEdit::new()
            .range(40, 2000)
            .value(ANY_SIZE_DEFAULT_HEIGHT)
            .accessible_name("Screen height")
            .visible(false)
            .bounds(208, 72, 72, 21)
            .on_change(|value| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Height(value)))),
    );
    let size_hint = form.add(
        Label::new("Width and height for Any Size Window.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .visible(false)
            .bounds(292, 76, width - 304, 14),
    );
    let start_group = form.add(GroupBox::new("Start From").bounds(12, 100, width - 24, 398));
    let radio_empty = form.add_to(
        start_group,
        RadioButton::new("&Empty")
            .checked(true)
            .bounds(14, 20, 110, 18)
            .on_select(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(0)))),
    );
    let radio_frame = form.add_to(
        start_group,
        RadioButton::new("Ready &Frame")
            .bounds(132, 20, 130, 18)
            .on_select(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(1)))),
    );
    let radio_copy = form.add_to(
        start_group,
        RadioButton::new("Copy an E&xisting Screen")
            .bounds(270, 20, 190, 18)
            .on_select(Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Start(2)))),
    );
    let empty_hint = form.add_to(
        start_group,
        Label::new("Starts with an empty screen. Add parts from the palette beside the surface.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(14, 60, width - 52, 32),
    );
    let frame_list = form.add_to(
        start_group,
        ListView::new()
            .accessible_name("Client window backgrounds")
            .style(ListViewStyle::LargeIcon)
            .large_cell_size(96, 88)
            .images(ImageList::new(48, 48))
            .row_select(true)
            .hide_selection(false)
            .show_header(false)
            .bounds(10, 48, width - 44, 318)
            .on_change(|row| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Frame(row))))
            .on_activate(|row| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::FrameActivate(row)))),
    );
    let screen_list = form.add_to(
        start_group,
        ListView::new()
            .accessible_name("Screens to copy")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(bevel::Column::new("Screen").width(330))
            .column(bevel::Column::new("Kind").width(130))
            .bounds(10, 48, width - 44, 318)
            .on_change(|row| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Copy(row))))
            .on_activate(|row| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::CopyActivate(row)))),
    );
    let validation = form.add(
        Label::new("")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::ErrorText)
            .bounds(14, height - 54, width - 28, 16),
    );
    let ok = form.add(
        Button::new("Create")
            .default(true)
            .accessible_name("Create the new screen")
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 82 - 8 - 76, height - 35, 82, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 76, height - 35, 76, 23),
    );
    let form_id = form.id();
    let mut dialog = NewScreenDialog {
        form: form_id,
        name,
        kind: 0,
        start: 0,
        frames,
        screens,
        frame_selected: None,
        screen_selected: None,
        kind_combo,
        radios: [radio_empty, radio_frame, radio_copy],
        empty_hint,
        frame_list,
        screen_list,
        width: ANY_SIZE_DEFAULT_WIDTH,
        height: ANY_SIZE_DEFAULT_HEIGHT,
        width_label,
        height_label,
        width_spin,
        height_spin,
        size_hint,
        validation,
        ok,
        frame_images: ImageList::new(48, 48),
    };
    refresh_new_dialog(&mut dialog, ui, &data, source);
    ui.focus(name_edit);
    ui[name_edit].select_all();
    app.gui_screen_dialog = Some(GuiScreenDialog::New(dialog));
}

fn refresh_new_dialog(
    dialog: &mut NewScreenDialog,
    ui: &mut Ui<Msg>,
    data: &GuiData,
    source: Option<&AppBitmapSource>,
) {
    dialog.frame_images = ImageList::new(48, 48);
    let frame_items: Vec<ListItem> = dialog
        .frames
        .iter()
        .enumerate()
        .map(|(index, frame)| {
            dialog.frame_images.push(frame_thumb(data, source, frame));
            ListItem::new(frame.name.clone()).image(index)
        })
        .collect();
    ui[dialog.frame_list].set_images(dialog.frame_images.clone());
    ui[dialog.frame_list].set_items(frame_items);
    if dialog
        .frame_selected
        .is_none_or(|row| row >= dialog.frames.len())
    {
        let preferred = if dialog.kind == 0 && dialog.frames.first().is_some_and(is_any_size_frame)
        {
            0
        } else {
            dialog
                .frames
                .iter()
                .position(|frame| !is_any_size_frame(frame))
                .unwrap_or(0)
        };
        dialog.frame_selected = (!dialog.frames.is_empty()).then_some(preferred);
    }
    ui[dialog.frame_list].select(dialog.frame_selected);
    let screen_items: Vec<ListItem> = dialog
        .screens
        .iter()
        .map(|(_, name, kind)| ListItem::new(name.clone()).subitem(kind.clone()))
        .collect();
    ui[dialog.screen_list].set_items(screen_items);
    if dialog
        .screen_selected
        .is_none_or(|row| row >= dialog.screens.len())
    {
        dialog.screen_selected = (!dialog.screens.is_empty()).then_some(0);
    }
    ui[dialog.screen_list].select(dialog.screen_selected);

    for (index, radio) in dialog.radios.iter().enumerate() {
        ui[*radio].set_checked(dialog.start == index);
    }
    ui[dialog.empty_hint].set_visible(dialog.start == 0);
    ui[dialog.frame_list].set_visible(dialog.start == 1);
    ui[dialog.screen_list].set_visible(dialog.start == 2);
    ui[dialog.kind_combo].select(Some(dialog.kind.min(KIND_LABELS.len() - 1)));
    let any_size = dialog.start == 1
        && dialog
            .frame_selected
            .and_then(|row| dialog.frames.get(row))
            .is_some_and(is_any_size_frame);
    for handle in [dialog.width_label, dialog.height_label, dialog.size_hint] {
        ui[handle].set_visible(any_size);
    }
    for handle in [dialog.width_spin, dialog.height_spin] {
        ui[handle].set_visible(any_size);
    }
    if ui[dialog.width_spin].get_value() != dialog.width {
        ui[dialog.width_spin].set_value(dialog.width);
    }
    if ui[dialog.height_spin].get_value() != dialog.height {
        ui[dialog.height_spin].set_value(dialog.height);
    }

    let trimmed = dialog.name.trim();
    let error = if trimmed.is_empty() {
        Some("Enter a name for the screen.")
    } else if dialog.start == 1 && dialog.frames.is_empty() {
        Some("There are no client window backgrounds to use.")
    } else if dialog.start == 2 && dialog.screens.is_empty() {
        Some("There are no screens to copy.")
    } else if any_size && (dialog.width < 40 || dialog.height < 40) {
        Some("Width and height must be at least 40 pixels.")
    } else {
        None
    };
    ui[dialog.validation].set_caption(error.unwrap_or("").to_owned());
    ui[dialog.ok].set_enabled(error.is_none());
}

pub(crate) fn open_rename_screen(app: &mut App, ui: &mut Ui<Msg>, screen_key: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    if !project.gui.screens.contains_key(screen_key) {
        status::set_message(
            ui,
            app.status,
            "Only screens made in this project can be renamed",
        );
        return;
    }
    let data = project.gui_data();
    let Some(screen) = data.screens.get(screen_key) else {
        return;
    };
    let width = 420;
    let height = 150;
    let name = screen.name.clone();
    let title = format!("Rename {}", screen.name);
    let mut form = ui
        .form()
        .caption(&title)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(|result| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Closed(result))));
    form.add(Label::new("Screen &name:").bounds(12, 16, 90, 14));
    let edit = form.add(
        Edit::new(&name)
            .accessible_name("Screen name")
            .max_length(64)
            .bounds(12, 34, width - 24, 21)
            .on_change(|text| Msg::Gui(GuiMsg::ScreenDialog(ScreenDialogMsg::Name(text)))),
    );
    let validation = form.add(
        Label::new("")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::ErrorText)
            .bounds(12, 66, width - 24, 16),
    );
    let ok = form.add(
        Button::new("Rename")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 82 - 8 - 76, height - 35, 82, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 76, height - 35, 76, 23),
    );
    let form_id = form.id();
    ui.focus(edit);
    ui[edit].select_all();
    ui[ok].set_enabled(!name.trim().is_empty());
    app.gui_screen_dialog = Some(GuiScreenDialog::Rename(RenameScreenDialog {
        form: form_id,
        screen_key: screen_key.to_owned(),
        name,
        validation,
        ok,
    }));
}

pub(crate) fn handle_screen_dialog_message(
    app: &mut App,
    ui: &mut Ui<Msg>,
    message: ScreenDialogMsg,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let source = app.bitmaps.clone();
    match message {
        ScreenDialogMsg::Closed(result) => {
            let Some(dialog) = app.gui_screen_dialog.take() else {
                return;
            };
            let form = match &dialog {
                GuiScreenDialog::New(new) => new.form,
                GuiScreenDialog::Rename(rename) => rename.form,
            };
            if result != ModalResult::Ok {
                ui.close(form);
                return;
            }
            match dialog {
                GuiScreenDialog::New(new) => {
                    ui.close(form);
                    finish_new_screen(app, ui, &project, &data, &new, source.as_ref());
                }
                GuiScreenDialog::Rename(rename) => {
                    let new_name = rename.name.trim().to_owned();
                    if new_name.is_empty() {
                        return;
                    }
                    ui.close(form);
                    finish_rename_screen(app, ui, &rename.screen_key, &new_name);
                }
            }
        }
        ScreenDialogMsg::Name(text) => match app.gui_screen_dialog.as_mut() {
            Some(GuiScreenDialog::New(dialog)) => {
                dialog.name = text;
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
                let form = dialog.form;
                let _ = form;
            }
            Some(GuiScreenDialog::Rename(dialog)) => {
                dialog.name = text;
                let empty = dialog.name.trim().is_empty();
                ui[dialog.validation].set_caption(
                    if empty {
                        "Enter a name for the screen."
                    } else {
                        ""
                    }
                    .to_owned(),
                );
                ui[dialog.ok].set_enabled(!empty);
            }
            None => {}
        },
        ScreenDialogMsg::Kind(index) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut() {
                dialog.kind = index.min(KIND_LABELS.len() - 1);
                if dialog.kind == 0 && dialog.frames.first().is_some_and(is_any_size_frame) {
                    dialog.frame_selected = Some(0);
                } else if dialog
                    .frame_selected
                    .and_then(|row| dialog.frames.get(row))
                    .is_some_and(is_any_size_frame)
                {
                    dialog.frame_selected = dialog
                        .frames
                        .iter()
                        .position(|frame| !is_any_size_frame(frame));
                }
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
            }
        }
        ScreenDialogMsg::Start(index) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut() {
                dialog.start = index.min(2);
                if dialog.start == 1 && dialog.frame_selected.is_none() {
                    dialog.frame_selected = if dialog.kind == 0
                        && dialog.frames.first().is_some_and(is_any_size_frame)
                    {
                        Some(0)
                    } else {
                        dialog
                            .frames
                            .iter()
                            .position(|frame| !is_any_size_frame(frame))
                    };
                }
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
            }
        }
        ScreenDialogMsg::Width(width) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut() {
                dialog.width = width.max(40);
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
            }
        }
        ScreenDialogMsg::Height(height) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut() {
                dialog.height = height.max(40);
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
            }
        }
        ScreenDialogMsg::Frame(row) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut() {
                dialog.frame_selected = row.filter(|row| *row < dialog.frames.len());
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
            }
        }
        ScreenDialogMsg::Copy(row) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut() {
                dialog.screen_selected = row.filter(|row| *row < dialog.screens.len());
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
            }
        }
        ScreenDialogMsg::FrameActivate(row) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut()
                && row < dialog.frames.len()
            {
                dialog.start = 1;
                dialog.frame_selected = Some(row);
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
                let form = dialog.form;
                ui.close(form);
                if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.take() {
                    finish_new_screen(app, ui, &project, &data, &dialog, source.as_ref());
                }
            }
        }
        ScreenDialogMsg::CopyActivate(row) => {
            if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.as_mut()
                && row < dialog.screens.len()
            {
                dialog.start = 2;
                dialog.screen_selected = Some(row);
                refresh_new_dialog(dialog, ui, &data, source.as_ref());
                let form = dialog.form;
                ui.close(form);
                if let Some(GuiScreenDialog::New(dialog)) = app.gui_screen_dialog.take() {
                    finish_new_screen(app, ui, &project, &data, &dialog, source.as_ref());
                }
            }
        }
        ScreenDialogMsg::Accept => {
            if app.gui_screen_dialog.is_some() {
                handle_screen_dialog_message(app, ui, ScreenDialogMsg::Closed(ModalResult::Ok));
            }
        }
    }
}

fn finish_new_screen(
    app: &mut App,
    ui: &mut Ui<Msg>,
    project: &Project,
    data: &GuiData,
    dialog: &NewScreenDialog,
    _source: Option<&AppBitmapSource>,
) {
    let name = dialog.name.trim().to_owned();
    if name.is_empty() {
        return;
    }
    let kind = kind_from_index(dialog.kind);
    let key = unique_screen_key(data, &name);
    let mut copied_from: Option<String> = None;
    let screen = match dialog.start {
        1 => {
            let Some(frame) = dialog
                .frame_selected
                .and_then(|index| dialog.frames.get(index))
            else {
                return;
            };
            let size = is_any_size_frame(frame).then_some((dialog.width, dialog.height));
            screen_from_frame(data, key.clone(), name.clone(), kind, frame, size)
        }
        2 => {
            let Some((source_key, _, _)) = dialog
                .screen_selected
                .and_then(|index| dialog.screens.get(index))
            else {
                return;
            };
            let Some(source) = data.screens.get(source_key) else {
                return;
            };
            copied_from = Some(source_key.clone());
            screen_from_copy(source, key.clone(), name.clone(), kind, next_layer(data))
        }
        _ => screen_from_empty(key.clone(), name.clone(), kind, next_layer(data)),
    };
    let _ = project;
    let relative = format!("screens/{key}.toml");
    let text = gui::write::write_screen(&screen);
    let before = app
        .open
        .as_ref()
        .and_then(|open| open.project.gui.file_toml(&relative));
    let added_values = copied_from
        .as_deref()
        .map(|source| local_copy_values(data, source, &key, &name))
        .unwrap_or_default();
    let values_relative = "values.toml";
    let before_values = app
        .open
        .as_ref()
        .and_then(|open| open.project.gui.file_toml(values_relative));
    let after_values = (!added_values.is_empty()).then(|| {
        let mut values = data.values.clone();
        for (key, value) in added_values {
            values.insert(key, value);
        }
        gui::write::write_values(&values.values().cloned().collect::<Vec<_>>())
    });
    let applied = app
        .edit_project(|project, _refs| -> Result<(), String> {
            project
                .set_gui_file(&relative, &text)
                .map_err(|error| error.to_string())?;
            if let Some(values) = &after_values {
                project
                    .set_gui_file(values_relative, values)
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        })
        .map(|result| result.is_ok())
        .unwrap_or(false);
    if !applied {
        status::set_message(ui, app.status, "Could not create the screen");
        return;
    }
    let doc_key = DocKey::GuiScreen(key.clone());
    super::open_document(app, ui, &doc_key, false);
    let mut changes = vec![GuiFileChange {
        relative,
        before,
        after: Some(text),
    }];
    if after_values.is_some() {
        changes.push(GuiFileChange {
            relative: values_relative.to_owned(),
            before: before_values,
            after: after_values,
        });
    }
    super::record_history_and_refresh(app, ui, &doc_key, "New Screen", changes, false);
    app.show_document_in_project_tree(ui, &doc_key);
    status::set_message(ui, app.status, format!("Created screen {name}"));
}

fn finish_rename_screen(app: &mut App, ui: &mut Ui<Msg>, screen_key: &str, name: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let mut data = project.gui_data();
    let Some(screen) = data.screens.get_mut(screen_key) else {
        return;
    };
    if screen.name == name {
        return;
    }
    screen.name = name.to_owned();
    let relative = format!("screens/{screen_key}.toml");
    let before = project.gui.file_toml(&relative);
    let after = gui::write::write_screen(&data.screens[screen_key]);
    let applied = app
        .edit_project(|project, _refs| -> Result<(), String> {
            project
                .set_gui_file(&relative, &after)
                .map_err(|error| error.to_string())
        })
        .map(|result| result.is_ok())
        .unwrap_or(false);
    if !applied {
        status::set_message(ui, app.status, "Could not rename the screen");
        return;
    }
    let history = ensure_history_doc(app, ui, screen_key);
    let Some(history) = history else {
        return;
    };
    super::record_history_and_refresh(
        app,
        ui,
        &history,
        "Rename Screen",
        vec![GuiFileChange {
            relative,
            before,
            after: Some(after),
        }],
        false,
    );
    status::set_message(ui, app.status, format!("Renamed screen to {name}"));
}

fn ensure_history_doc(app: &mut App, ui: &mut Ui<Msg>, screen_key: &str) -> Option<DocKey> {
    let key = DocKey::GuiScreen(screen_key.to_owned());
    if app.documents.iter().any(|document| document.key == key) {
        return Some(key);
    }
    if let Some(active) = app.active_document_key(ui)
        && matches!(
            active,
            DocKey::GuiScreen(_) | DocKey::GuiTheme | DocKey::GuiMessages
        )
    {
        return Some(active);
    }
    if let Some(document) = app.documents.iter().find(|document| {
        matches!(
            document.key,
            DocKey::GuiScreen(_) | DocKey::GuiTheme | DocKey::GuiMessages
        )
    }) {
        return Some(document.key.clone());
    }
    if app
        .open
        .as_ref()
        .is_some_and(|open| open.project.gui_data().screens.contains_key(screen_key))
    {
        super::open_document(app, ui, &key, false);
        return Some(key);
    }
    None
}

pub(crate) fn duplicate_screen(app: &mut App, ui: &mut Ui<Msg>, screen_key: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let Some(source) = data.screens.get(screen_key) else {
        return;
    };
    let base_name = format!("{} Copy", source.name);
    let mut name = base_name.clone();
    let mut suffix = 2;
    while data.screens.values().any(|screen| screen.name == name) {
        name = format!("{base_name} {suffix}");
        suffix += 1;
    }
    let key = unique_screen_key(&data, &name);
    let screen = screen_from_copy(
        source,
        key.clone(),
        name.clone(),
        source.kind,
        next_layer(&data),
    );
    let relative = format!("screens/{key}.toml");
    let text = gui::write::write_screen(&screen);
    let before = project.gui.file_toml(&relative);
    let added_values = local_copy_values(&data, screen_key, &key, &name);
    let values_relative = "values.toml";
    let before_values = project.gui.file_toml(values_relative);
    let after_values = (!added_values.is_empty()).then(|| {
        let mut values = data.values.clone();
        for (key, value) in added_values {
            values.insert(key, value);
        }
        gui::write::write_values(&values.values().cloned().collect::<Vec<_>>())
    });
    let applied = app
        .edit_project(|project, _refs| -> Result<(), String> {
            project
                .set_gui_file(&relative, &text)
                .map_err(|error| error.to_string())?;
            if let Some(values) = &after_values {
                project
                    .set_gui_file(values_relative, values)
                    .map_err(|error| error.to_string())?;
            }
            Ok(())
        })
        .map(|result| result.is_ok())
        .unwrap_or(false);
    if !applied {
        status::set_message(ui, app.status, "Could not duplicate the screen");
        return;
    }
    let doc_key = DocKey::GuiScreen(key);
    super::open_document(app, ui, &doc_key, false);
    let mut changes = vec![GuiFileChange {
        relative,
        before,
        after: Some(text),
    }];
    if after_values.is_some() {
        changes.push(GuiFileChange {
            relative: values_relative.to_owned(),
            before: before_values,
            after: after_values,
        });
    }
    super::record_history_and_refresh(app, ui, &doc_key, "Duplicate Screen", changes, false);
    app.show_document_in_project_tree(ui, &doc_key);
    status::set_message(ui, app.status, format!("Duplicated screen as {name}"));
}

fn part_label(screen: &Screen, element: &Element) -> String {
    let name = if element.name.trim().is_empty() {
        crate::display::humanize_slug(&element.id)
    } else {
        element.name.clone()
    };
    format!("{} \u{00b7} {name}", screen.name)
}

pub(crate) fn screen_uses(data: &GuiData, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for action in data.actions.values() {
        if action.opens.iter().any(|item| item == key)
            || action.closes.iter().any(|item| item == key)
        {
            let name = if action.name.trim().is_empty() {
                crate::display::humanize_slug(&action.key)
            } else {
                action.name.clone()
            };
            out.push(format!("Action: {name}"));
        }
    }
    for screen in data.screens.values() {
        if screen.key == key {
            continue;
        }
        if screen.closes.iter().any(|item| item == key) {
            out.push(format!("Screen: {} (closes it)", screen.name));
        }
        for preview in &screen.previews {
            if preview.open.iter().any(|item| item == key) {
                out.push(format!(
                    "Screen: {} (preview {})",
                    screen.name, preview.name
                ));
            }
        }
        for element in &screen.elements {
            if element
                .tooltip
                .as_ref()
                .is_some_and(|tooltip| tooltip.screen == key)
            {
                out.push(format!("Part: {}", part_label(screen, element)));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

pub(crate) fn sprite_uses(data: &GuiData, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for screen in data.screens.values() {
        for element in &screen.elements {
            let mut used = element.sprite.as_deref() == Some(key);
            for part in [&element.up, &element.down, &element.thumb]
                .into_iter()
                .flatten()
            {
                used |= part.sprite == key;
            }
            if let Some(knob) = &element.knob {
                used |= knob.sprite == key;
            }
            for case in &element.cases {
                used |= case.fields.sprite.as_deref() == Some(key);
            }
            if used {
                out.push(format!("Part: {}", part_label(screen, element)));
            }
        }
    }
    for value in data.values.values() {
        if value.choices.iter().any(|choice| choice == key)
            || matches!(&value.sample, Some(GuiValue::Text(text)) if text == key)
        {
            out.push(format!("Value: {}", value.name));
        }
    }
    for part in data.parts.values() {
        if part.elements.iter().any(|element| {
            element.sprite.as_deref() == Some(key)
                || [&element.up, &element.down, &element.thumb]
                    .into_iter()
                    .flatten()
                    .any(|part| part.sprite == key)
        }) {
            out.push(format!("Part: {}", part.name));
        }
    }
    out.sort();
    out.dedup();
    out
}

pub(crate) fn action_uses(data: &GuiData, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    for screen in data.screens.values() {
        for element in &screen.elements {
            let mut used = [
                &element.action,
                &element.right_action,
                &element.double_action,
            ]
            .into_iter()
            .flatten()
            .any(|action| action == key);
            used |= element.drop.iter().any(|rule| rule.action == key);
            for part in [&element.up, &element.down, &element.thumb]
                .into_iter()
                .flatten()
            {
                used |= part.action.as_deref() == Some(key);
            }
            for case in &element.cases {
                used |= [
                    case.fields
                        .action
                        .as_ref()
                        .and_then(|value| value.as_deref()),
                    case.fields
                        .right_action
                        .as_ref()
                        .and_then(|value| value.as_deref()),
                    case.fields
                        .double_action
                        .as_ref()
                        .and_then(|value| value.as_deref()),
                ]
                .into_iter()
                .flatten()
                .any(|action| action == key);
                if let Some(rules) = &case.fields.drop {
                    used |= rules.iter().any(|rule| rule.action == key);
                }
            }
            if used {
                out.push(format!("Part: {}", part_label(screen, element)));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn template_uses_key(template: &str, key: &str) -> bool {
    gui::template::parse_template(template)
        .map(|parts| {
            parts.iter().any(|part| {
                matches!(part, gui::template::TemplatePart::Value { key: value, .. } if value == key)
            })
        })
        .unwrap_or(false)
}

fn condition_uses_key(condition: &gui::Condition, key: &str) -> bool {
    match condition {
        gui::Condition::All(items) | gui::Condition::Any(items) => {
            items.iter().any(|item| condition_uses_key(item, key))
        }
        gui::Condition::Test(test) => {
            matches!(&test.subject, gui::Subject::Value(value) if value == key)
                || match &test.op {
                    gui::ConditionOp::Is(gui::Operand::Value(value))
                    | gui::ConditionOp::Not(gui::Operand::Value(value))
                    | gui::ConditionOp::MoreThan(gui::Operand::Value(value))
                    | gui::ConditionOp::LessThan(gui::Operand::Value(value)) => value == key,
                    _ => false,
                }
        }
    }
}

pub(crate) fn value_uses(data: &GuiData, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let numeric = |value: &Option<gui::NumericRef>| matches!(value, Some(gui::NumericRef::Value(key_name)) if key_name == key);
    for screen in data.screens.values() {
        let mut screen_level = screen
            .when
            .iter()
            .any(|condition| condition_uses_key(condition, key));
        for layout in &screen.layouts {
            screen_level |= layout
                .when
                .iter()
                .any(|condition| condition_uses_key(condition, key));
        }
        for preview in &screen.previews {
            if preview.values.contains_key(key) {
                screen_level = true;
            }
        }
        if screen_level {
            out.push(format!("Screen: {}", screen.name));
        }
        for element in &screen.elements {
            let mut used = element
                .when
                .iter()
                .any(|condition| condition_uses_key(condition, key));
            used |= element.shift.iter().any(|rule| rule.value == key);
            for slot in [
                element.source.as_deref(),
                element.value.as_deref(),
                element.offset.as_deref(),
                element.sprite_value.as_deref(),
                element.color_value.as_deref(),
                element.style_value.as_deref(),
                element.alpha_value.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                used |= slot == key;
            }
            used |= numeric(&element.min)
                || numeric(&element.max)
                || numeric(&element.frame)
                || numeric(&element.position)
                || numeric(&element.cell_height)
                || matches!(&element.direction, Some(gui::NumericRef::Value(value)) if value == key);
            for template in [&element.text, &element.caption, &element.hint]
                .into_iter()
                .flatten()
            {
                used |= template_uses_key(template, key);
            }
            for case in &element.cases {
                used |= case
                    .when
                    .iter()
                    .any(|condition| condition_uses_key(condition, key));
                for template in [
                    case.fields.text.as_ref(),
                    case.fields.caption.as_ref(),
                    case.fields.hint.as_ref().and_then(|value| value.as_ref()),
                ]
                .into_iter()
                .flatten()
                {
                    used |= template_uses_key(template, key);
                }
                for slot in [
                    case.fields.source.as_deref(),
                    case.fields.value.as_deref(),
                    case.fields.offset.as_deref(),
                    case.fields.sprite_value.as_deref(),
                    case.fields.color_value.as_deref(),
                    case.fields.style_value.as_deref(),
                    case.fields.alpha_value.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    used |= slot == key;
                }
                used |= numeric(&case.fields.min)
                    || numeric(&case.fields.max)
                    || numeric(&case.fields.frame)
                    || numeric(&case.fields.position)
                    || numeric(&case.fields.cell_height)
                    || matches!(&case.fields.direction, Some(gui::NumericRef::Value(value)) if value == key);
            }
            if used {
                out.push(format!("Part: {}", part_label(screen, element)));
            }
        }
    }
    for message in data.messages.messages.values() {
        if template_uses_key(&message.text, key)
            || message
                .when
                .iter()
                .any(|condition| condition_uses_key(condition, key))
        {
            let name = if message.name.trim().is_empty() {
                crate::display::humanize_slug(&message.key)
            } else {
                message.name.clone()
            };
            out.push(format!("Message: {name}"));
        }
    }
    out.sort();
    out.dedup();
    out
}

// --- delete confirmation ---------------------------------------------------

#[derive(Debug, Clone)]
pub enum DeletePending {
    Screen { key: String, history: DocKey },
    Sprite { key: String, history: DocKey },
    Value { key: String, history: DocKey },
    Action { key: String, history: DocKey },
}

pub struct GuiDeletePrompt {
    pub form: FormId,
    pub pending: DeletePending,
    #[allow(dead_code)]
    pub uses: Vec<String>,
}

pub(crate) fn show_delete_prompt(
    ui: &mut Ui<Msg>,
    owner: FormId,
    title: &str,
    message: &str,
    uses: &[String],
    pending: DeletePending,
) -> GuiDeletePrompt {
    let width = 500;
    let rows = uses.len().clamp(1, 8) as i32;
    let height = 128 + rows * (crate::list_style::TEXT_ROW_HEIGHT + 2);
    let mut form = ui
        .form()
        .caption(title)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(|result| Msg::Gui(GuiMsg::DeletePromptClosed(result)));
    form.add(
        Label::new(message)
            .show_accel_char(false)
            .auto_size(false)
            .word_wrap(true)
            .bounds(12, 12, width - 24, 34),
    );
    if !uses.is_empty() {
        form.add(
            Label::new("This is used here:")
                .show_accel_char(false)
                .bounds(12, 50, width - 24, 16),
        );
        let items: Vec<ListItem> = uses
            .iter()
            .map(|line| ListItem::new(line.clone()))
            .collect();
        form.add(
            ListView::new()
                .accessible_name("Where it is used")
                .style(ListViewStyle::Report)
                .row_height(crate::list_style::TEXT_ROW_HEIGHT)
                .row_select(true)
                .show_header(false)
                .column(bevel::Column::new("Used by").width(width - 34))
                .items(items)
                .bounds(
                    12,
                    68,
                    width - 24,
                    rows * (crate::list_style::TEXT_ROW_HEIGHT + 2),
                ),
        );
    }
    let button_y = height - 35;
    let delete = form.add(
        Button::new("Delete")
            .accessible_name("Delete it anyway")
            .bounds(width - 12 - 82 - 8 - 76, button_y, 82, 23)
            .on_click(Msg::Gui(GuiMsg::DeletePromptClosed(ModalResult::Ok))),
    );
    form.add(
        Button::new("Cancel")
            .default(true)
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 76, button_y, 76, 23),
    );
    let form_id = form.id();
    ui.focus(delete);
    GuiDeletePrompt {
        form: form_id,
        pending,
        uses: uses.to_vec(),
    }
}

pub(crate) fn handle_delete_prompt_closed(app: &mut App, ui: &mut Ui<Msg>, result: ModalResult) {
    let Some(prompt) = app.gui_delete_prompt.take() else {
        return;
    };
    ui.close(prompt.form);
    if result != ModalResult::Ok {
        return;
    }
    perform_delete(app, ui, prompt.pending);
}

fn apply_changes(
    app: &mut App,
    ui: &mut Ui<Msg>,
    history: &DocKey,
    label: &str,
    relative: &str,
    after: Option<String>,
) -> bool {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return false;
    };
    let before = project.gui.file_toml(relative);
    if before == after {
        return false;
    }
    let applied = app
        .edit_project(|project, _refs| -> Result<(), String> {
            let ok = match &after {
                Some(text) => project
                    .set_gui_file(relative, text)
                    .map_err(|error| error.to_string())
                    .map(|_| true),
                None => {
                    project.remove_gui_file(relative);
                    Ok(true)
                }
            };
            ok.map(|_| ())
        })
        .map(|result| result.is_ok())
        .unwrap_or(false);
    if !applied {
        status::set_message(ui, app.status, "Could not delete that item");
        return false;
    }
    super::record_history_and_refresh(
        app,
        ui,
        history,
        label,
        vec![GuiFileChange {
            relative: relative.to_owned(),
            before,
            after,
        }],
        false,
    );
    true
}

fn perform_delete(app: &mut App, ui: &mut Ui<Msg>, pending: DeletePending) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    match pending {
        DeletePending::Screen { key, history } => {
            let relative = format!("screens/{key}.toml");
            let data = project.gui_data();
            let label = data
                .screens
                .get(&key)
                .map(|screen| format!("Delete screen {}", screen.name))
                .unwrap_or_else(|| "Delete Screen".to_owned());
            let mut remaining = data.clone();
            remaining.screens.remove(&key);
            let builtin = super::builtin_for(&project);
            let mut drop_values = Vec::new();
            if let Some(overlay) = &project.gui.values {
                for suffix in ["page", "scroll"] {
                    let value_key = format!("{key}.{suffix}");
                    if overlay.contains_key(&value_key)
                        && !builtin.values.contains_key(&value_key)
                        && value_uses(&remaining, &value_key).is_empty()
                    {
                        drop_values.push(value_key);
                    }
                }
            }
            let mut changes = vec![GuiFileChange {
                relative: relative.clone(),
                before: project.gui.file_toml(&relative),
                after: None,
            }];
            if !drop_values.is_empty() {
                let values_relative = "values.toml";
                let before_values = project.gui.file_toml(values_relative);
                let mut values = project.gui.values.clone().unwrap_or_default();
                for value_key in &drop_values {
                    values.remove(value_key);
                }
                let after = gui::write::write_values(&values.values().cloned().collect::<Vec<_>>());
                changes.push(GuiFileChange {
                    relative: values_relative.to_owned(),
                    before: before_values,
                    after: Some(after),
                });
            }
            let applied = app
                .edit_project(|project, _refs| -> Result<(), String> {
                    for change in &changes {
                        let ok = match &change.after {
                            Some(text) => project
                                .set_gui_file(&change.relative, text)
                                .map_err(|error| error.to_string())
                                .map(|_| true),
                            None => {
                                let removed = project.remove_gui_file(&change.relative);
                                Ok(change.before.is_none() || removed)
                            }
                        };
                        ok?;
                    }
                    Ok(())
                })
                .map(|result| result.is_ok())
                .unwrap_or(false);
            if applied {
                super::record_history_and_refresh(app, ui, &history, &label, changes, false);
                status::set_message(ui, app.status, "Deleted screen");
            } else {
                status::set_message(ui, app.status, "Could not delete that item");
            }
        }
        DeletePending::Sprite { key, history } => {
            if let Some(picker) = app.gui_picker.take() {
                ui.close(picker.form);
            }
            let mut data = project.gui_data();
            data.sprites.remove(&key);
            let after =
                gui::write::write_sprites(&data.sprites.values().cloned().collect::<Vec<_>>());
            if apply_changes(
                app,
                ui,
                &history,
                "Delete Picture",
                "sprites.toml",
                Some(after),
            ) {
                status::set_message(ui, app.status, "Deleted picture");
            }
        }
        DeletePending::Value { key, history } => {
            if let Some(chooser) = app.gui_chooser.take() {
                ui.close(chooser.form);
            }
            let mut data = project.gui_data();
            data.values.remove(&key);
            let after =
                gui::write::write_values(&data.values.values().cloned().collect::<Vec<_>>());
            if apply_changes(
                app,
                ui,
                &history,
                "Delete Value",
                "values.toml",
                Some(after),
            ) {
                status::set_message(ui, app.status, "Deleted value");
            }
        }
        DeletePending::Action { key, history } => {
            if let Some(chooser) = app.gui_chooser.take() {
                ui.close(chooser.form);
            }
            let mut data = project.gui_data();
            data.actions.remove(&key);
            let after =
                gui::write::write_actions(&data.actions.values().cloned().collect::<Vec<_>>());
            if apply_changes(
                app,
                ui,
                &history,
                "Delete Action",
                "actions.toml",
                Some(after),
            ) {
                status::set_message(ui, app.status, "Deleted action");
            }
        }
    }
}

pub(crate) fn request_delete_screen(app: &mut App, ui: &mut Ui<Msg>, key: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    if !project.gui.screens.contains_key(key) {
        status::set_message(
            ui,
            app.status,
            "Only screens made in this project can be deleted",
        );
        return;
    }
    let data = project.gui_data();
    let Some(screen) = data.screens.get(key) else {
        return;
    };
    let uses = screen_uses(&data, key);
    let history = if let Some(document) = app
        .documents
        .iter()
        .find(|document| document.key == DocKey::GuiScreen(key.to_owned()))
    {
        document.key.clone()
    } else {
        match ensure_history_doc(app, ui, key) {
            Some(doc) => doc,
            None => return,
        }
    };
    if uses.is_empty() {
        perform_delete(
            app,
            ui,
            DeletePending::Screen {
                key: key.to_owned(),
                history,
            },
        );
        return;
    }
    let message = format!("Delete the screen \"{}\"?", screen.name);
    let prompt = show_delete_prompt(
        ui,
        app.form,
        "Delete Screen",
        &message,
        &uses,
        DeletePending::Screen {
            key: key.to_owned(),
            history,
        },
    );
    app.gui_delete_prompt = Some(prompt);
}

pub(crate) fn request_delete_sprite(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &str,
    history: DocKey,
    owner: FormId,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let Some(sprite) = data.sprites.get(key) else {
        return;
    };
    let name = crate::display::gui_sprite_name(&data, key);
    let _ = sprite;
    let uses = sprite_uses(&data, key);
    if uses.is_empty() {
        if let Some(picker) = app.gui_picker.take() {
            ui.close(picker.form);
        }
        perform_delete(
            app,
            ui,
            DeletePending::Sprite {
                key: key.to_owned(),
                history,
            },
        );
        return;
    }
    let message = format!("Delete the picture \"{name}\"?");
    let prompt = show_delete_prompt(
        ui,
        owner,
        "Delete Picture",
        &message,
        &uses,
        DeletePending::Sprite {
            key: key.to_owned(),
            history,
        },
    );
    app.gui_delete_prompt = Some(prompt);
}

pub(crate) fn request_delete_value(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &str,
    history: DocKey,
    owner: FormId,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let Some(value) = data.values.get(key) else {
        return;
    };
    let name = if value.name.trim().is_empty() {
        crate::display::humanize_slug(key)
    } else {
        value.name.clone()
    };
    let uses = value_uses(&data, key);
    if uses.is_empty() {
        if let Some(chooser) = app.gui_chooser.take() {
            ui.close(chooser.form);
        }
        perform_delete(
            app,
            ui,
            DeletePending::Value {
                key: key.to_owned(),
                history,
            },
        );
        return;
    }
    let message = format!("Delete the value \"{name}\"?");
    let prompt = show_delete_prompt(
        ui,
        owner,
        "Delete Value",
        &message,
        &uses,
        DeletePending::Value {
            key: key.to_owned(),
            history,
        },
    );
    app.gui_delete_prompt = Some(prompt);
}

pub(crate) fn request_delete_action(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &str,
    history: DocKey,
    owner: FormId,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let data = project.gui_data();
    let Some(action) = data.actions.get(key) else {
        return;
    };
    let name = if action.name.trim().is_empty() {
        crate::display::humanize_slug(key)
    } else {
        action.name.clone()
    };
    let uses = action_uses(&data, key);
    if uses.is_empty() {
        if let Some(chooser) = app.gui_chooser.take() {
            ui.close(chooser.form);
        }
        perform_delete(
            app,
            ui,
            DeletePending::Action {
                key: key.to_owned(),
                history,
            },
        );
        return;
    }
    let message = format!("Delete the action \"{name}\"?");
    let prompt = show_delete_prompt(
        ui,
        owner,
        "Delete Action",
        &message,
        &uses,
        DeletePending::Action {
            key: key.to_owned(),
            history,
        },
    );
    app.gui_delete_prompt = Some(prompt);
}

// --- small helper used by value/action chooser -----------------------------

pub(crate) fn unique_custom_key(
    _prefix: &str,
    name: &str,
    existing: impl Fn(&str) -> bool,
) -> String {
    let mut stem = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    while stem.contains("__") {
        stem = stem.replace("__", "_");
    }
    let stem = stem.trim_matches('_');
    let base = format!("custom.{}", if stem.is_empty() { "item" } else { stem });
    if !existing(&base) {
        return base;
    }
    let mut index = 2;
    loop {
        let candidate = format!("{base}_{index}");
        if !existing(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

pub(crate) fn create_value_def(
    data: &GuiData,
    name: &str,
    kind: ValueType,
    sample_text: &str,
    description: &str,
) -> ValueDef {
    let key = unique_custom_key("value", name, |key| data.values.contains_key(key));
    let sample_text = sample_text.trim();
    let sample = if sample_text.is_empty() {
        match kind {
            ValueType::Text | ValueType::Choice | ValueType::Color | ValueType::Graphic => {
                Some(GuiValue::Text(String::new()))
            }
            ValueType::Number => Some(GuiValue::Number(0)),
            ValueType::Flag => Some(GuiValue::Flag(false)),
            ValueType::List => Some(GuiValue::List(Vec::new())),
            ValueType::Figure => None,
        }
    } else {
        match kind {
            ValueType::Number => Some(GuiValue::Number(sample_text.parse().unwrap_or(0))),
            ValueType::Flag => Some(GuiValue::Flag(matches!(
                sample_text.to_ascii_lowercase().as_str(),
                "true" | "yes" | "1" | "on"
            ))),
            ValueType::List => Some(GuiValue::List(vec![GuiValue::Map(BTreeMap::from([(
                "item.text".to_owned(),
                GuiValue::Text(sample_text.to_owned()),
            )]))])),
            ValueType::Figure => None,
            _ => Some(GuiValue::Text(sample_text.to_owned())),
        }
    };
    ValueDef {
        key,
        name: name.trim().to_owned(),
        kind,
        description: description.trim().to_owned(),
        sample,
        fields: Vec::new(),
        choices: Vec::new(),
    }
}

pub(crate) fn create_action_def(data: &GuiData, name: &str, description: &str) -> ActionDef {
    ActionDef {
        key: unique_custom_key("action", name, |key| data.actions.contains_key(key)),
        name: name.trim().to_owned(),
        description: description.trim().to_owned(),
        opens: Vec::new(),
        closes: Vec::new(),
        messages: Vec::new(),
    }
}
