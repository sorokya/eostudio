//! Side-by-side comparison of the edited screen with the built-in client
//! default: both drawn with the shared renderer plus a list of differences.

use bevel::{
    Align, Bevel, Canvas, ColorRole, Column, Drawing, Handle, Image, Label, ListItem, ListView,
    ListViewStyle, Panel, Point, Rect, Ui,
};
use eostudio_core::gui::{self, Align as GuiAlign, Element, GuiData, Screen};
use eostudio_core::project::Project;

use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::gui_doc::render;
use crate::msg::{GuiMsg, Msg};
use crate::shell::status;

#[derive(Debug, Clone)]
pub struct CompareRow {
    pub part: Option<String>,
    pub part_name: String,
    pub property: String,
    pub current: String,
    pub default: String,
}

#[derive(Debug)]
pub struct GuiCompareDoc {
    pub screen: String,
    pub width: i32,
    pub height: i32,
    pub title: Handle<Label>,
    pub detail: Handle<Label>,
    pub current_label: Handle<Label>,
    pub default_label: Handle<Label>,
    pub current_canvas: Handle<Canvas<Msg>>,
    pub default_canvas: Handle<Canvas<Msg>>,
    pub list: Handle<ListView<Msg>>,
    pub rows: Vec<CompareRow>,
    pub current_image: Option<Image>,
    pub default_image: Option<Image>,
}

fn pretty_key(key: &str) -> String {
    crate::display::title_case_label(&key.replace(['-', '_'], " "))
}

fn part_name(element: Option<&Element>, id: &str) -> String {
    element
        .map(|element| {
            if element.name.trim().is_empty() {
                pretty_key(&element.id)
            } else {
                element.name.clone()
            }
        })
        .unwrap_or_else(|| pretty_key(id))
}

fn rect_text(rect: [i32; 4]) -> String {
    format!("{}, {} — {} × {}", rect[0], rect[1], rect[2], rect[3])
}

fn state_text(element: &Element) -> String {
    match &element.state {
        None => "(default)".to_owned(),
        Some(gui::StateRef::Name(name)) => pretty_key(name),
        Some(gui::StateRef::Value(key)) => format!("Value: {key}"),
    }
}

fn numeric_ref_text(value: Option<&gui::NumericRef>) -> String {
    match value {
        None => "(none)".to_owned(),
        Some(gui::NumericRef::Fixed(number)) => number.to_string(),
        Some(gui::NumericRef::Value(key)) => format!("Value: {key}"),
    }
}

fn align_text(align: Option<GuiAlign>) -> String {
    match align {
        None => "(default)".to_owned(),
        Some(GuiAlign::Left) => "Left".to_owned(),
        Some(GuiAlign::Center) => "Center".to_owned(),
        Some(GuiAlign::Right) => "Right".to_owned(),
        Some(GuiAlign::TopLeft) => "Top Left".to_owned(),
    }
}

fn action_display(data: &GuiData, action: Option<&str>) -> String {
    match action {
        None => "(none)".to_owned(),
        Some(key) => data
            .actions
            .get(key)
            .map(|action| {
                if action.name.trim().is_empty() {
                    pretty_key(key)
                } else {
                    action.name.clone()
                }
            })
            .unwrap_or_else(|| pretty_key(key)),
    }
}

fn element_fields(data: &GuiData, element: &Element) -> Vec<(&'static str, String)> {
    let mut out = vec![
        ("Name", element.name.clone()),
        ("Place", rect_text(element.rect)),
        (
            "Parent",
            element
                .parent
                .clone()
                .unwrap_or_else(|| "(screen)".to_owned()),
        ),
        (
            "Picture",
            element
                .sprite
                .as_deref()
                .map(|key| {
                    if data.sprites.contains_key(key) {
                        crate::display::gui_sprite_name(data, key)
                    } else {
                        pretty_key(key)
                    }
                })
                .unwrap_or_else(|| "(none)".to_owned()),
        ),
        ("Picture State", state_text(element)),
        ("Frame", numeric_ref_text(element.frame.as_ref())),
        (
            "Opacity",
            element
                .alpha
                .map_or_else(|| "255".to_owned(), |a| a.to_string()),
        ),
        ("Tile", if element.tile { "Yes" } else { "No" }.to_owned()),
        (
            "Color",
            element.color.clone().unwrap_or_else(|| "(none)".to_owned()),
        ),
        ("Text", element.text.clone().unwrap_or_default()),
        ("Caption", element.caption.clone().unwrap_or_default()),
        (
            "Style",
            element
                .style
                .as_deref()
                .map(pretty_key)
                .unwrap_or_else(|| "(none)".to_owned()),
        ),
        (
            "Underline",
            if element.underline.unwrap_or(false) {
                "Yes"
            } else {
                "No"
            }
            .to_owned(),
        ),
        (
            "Size",
            element.size.map_or_else(String::new, |v| v.to_string()),
        ),
        ("Align", align_text(element.align)),
        (
            "Wrap Width",
            element.wrap.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Line Height",
            element
                .line_height
                .map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Max Lines",
            element
                .max_lines
                .map_or_else(String::new, |v| v.to_string()),
        ),
        ("Value", element.value.clone().unwrap_or_default()),
        (
            "Max Length",
            element
                .max_length
                .map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Filter",
            element
                .filter
                .map_or_else(String::new, |filter| filter.as_str().to_owned()),
        ),
        (
            "Letter Case",
            element
                .letter_case
                .map_or_else(String::new, |case| case.as_str().to_owned()),
        ),
        (
            "Password",
            if element.password { "Yes" } else { "No" }.to_owned(),
        ),
        (
            "Multiline",
            if element.multiline { "Yes" } else { "No" }.to_owned(),
        ),
        (
            "Lines",
            element.lines.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Border",
            if element.border { "Yes" } else { "No" }.to_owned(),
        ),
        (
            "Background",
            if element.background { "Yes" } else { "No" }.to_owned(),
        ),
        (
            "Strength",
            if element.strength { "Yes" } else { "No" }.to_owned(),
        ),
        (
            "Spaces",
            element
                .spaces
                .map_or_else(String::new, |v| v.as_str().to_owned()),
        ),
        ("Minimum", numeric_ref_text(element.min.as_ref())),
        ("Maximum", numeric_ref_text(element.max.as_ref())),
        ("Items", element.source.clone().unwrap_or_default()),
        (
            "Rows",
            element.rows.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Columns",
            element.columns.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Cell Size",
            element
                .cell
                .map_or_else(String::new, |cell| format!("{} × {}", cell[0], cell[1])),
        ),
        (
            "Flow",
            element
                .flow
                .map_or_else(String::new, |v| v.as_str().to_owned()),
        ),
        ("Scrolls", element.target.clone().unwrap_or_default()),
        (
            "Travel",
            element.travel.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Step",
            element.step.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Repeat",
            element.repeat.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Segments",
            element.segments.map_or_else(String::new, |v| v.to_string()),
        ),
        (
            "Length",
            element.length.map_or_else(String::new, |v| v.to_string()),
        ),
        ("Direction", numeric_ref_text(element.direction.as_ref())),
        ("Pose", element.pose.clone().unwrap_or_default()),
        (
            "Special",
            element
                .special
                .as_deref()
                .map(pretty_key)
                .unwrap_or_default(),
        ),
        ("Action", action_display(data, element.action.as_deref())),
        (
            "Right Click Action",
            action_display(data, element.right_action.as_deref()),
        ),
        (
            "Double Click Action",
            action_display(data, element.double_action.as_deref()),
        ),
        (
            "Sound",
            element
                .sound
                .as_deref()
                .map(|key| {
                    data.sounds
                        .get(key)
                        .map(|sound| {
                            if sound.name.trim().is_empty() {
                                pretty_key(&sound.key)
                            } else {
                                sound.name.clone()
                            }
                        })
                        .unwrap_or_else(|| pretty_key(key))
                })
                .unwrap_or_else(|| "(none)".to_owned()),
        ),
        (
            "Drag",
            element
                .drag
                .map_or_else(String::new, |v| v.as_str().to_owned()),
        ),
        ("Message", element.hint.clone().unwrap_or_default()),
        (
            "Click Area",
            element
                .hit
                .map_or_else(|| "Same as picture".to_owned(), rect_text),
        ),
        (
            "Hover Area",
            element
                .hover_hit
                .map_or_else(|| "Same as click area".to_owned(), rect_text),
        ),
        (
            "Shown When",
            if element.when.is_empty() {
                "Always".to_owned()
            } else {
                format!("{} conditions", element.when.len())
            },
        ),
    ];
    out.retain(|(_, value)| !value.is_empty());
    out
}

fn build_rows(data: &GuiData, current: &Screen, default: &Screen) -> Vec<CompareRow> {
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for element in &current.elements {
        seen.insert(element.id.clone());
        let default_element = default
            .elements
            .iter()
            .find(|candidate| candidate.id == element.id);
        let name = part_name(Some(element), &element.id);
        let Some(default_element) = default_element else {
            rows.push(CompareRow {
                part: Some(element.id.clone()),
                part_name: name,
                property: "(whole part)".to_owned(),
                current: "Present".to_owned(),
                default: "Not in the client default".to_owned(),
            });
            continue;
        };
        let current_fields = element_fields(data, element);
        let default_fields = element_fields(data, default_element);
        for ((label, value), (_, default_value)) in current_fields.iter().zip(default_fields.iter())
        {
            if label == &"Shown When" && value != default_value {
                rows.push(CompareRow {
                    part: Some(element.id.clone()),
                    part_name: name.clone(),
                    property: (*label).to_owned(),
                    current: value.clone(),
                    default: default_value.clone(),
                });
                continue;
            }
            if value != default_value && label != &"Shown When" {
                rows.push(CompareRow {
                    part: Some(element.id.clone()),
                    part_name: name.clone(),
                    property: (*label).to_owned(),
                    current: value.clone(),
                    default: default_value.clone(),
                });
            }
        }
    }
    for element in &default.elements {
        if seen.contains(&element.id) {
            continue;
        }
        rows.push(CompareRow {
            part: None,
            part_name: part_name(Some(element), &element.id),
            property: "(whole part)".to_owned(),
            current: "Removed".to_owned(),
            default: "Present".to_owned(),
        });
    }
    rows
}

fn preview_for(data: &GuiData, key: &str) -> gui::Preview {
    let previews = render::preview_list(data, key);
    previews
        .iter()
        .find(|preview| preview.main)
        .or_else(|| previews.first())
        .cloned()
        .unwrap_or(gui::Preview {
            main: false,
            name: "Sample".to_owned(),
            hover: None,
            hovers: Vec::new(),
            pressed: None,
            focused: None,
            open: vec![key.to_owned()],
            values: Default::default(),
        })
}

pub(crate) fn open_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, preview_tab: bool) {
    let DocKey::GuiCompare { screen } = key else {
        return;
    };
    let screen = screen.clone();
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let source = app.bitmaps.clone();
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let root = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(
        app.dock,
        bevel::DockPanel::new(title.as_str())
            .id(id)
            .with_hint(format!("gui/screens/{screen}.toml"))
            .preview(preview_tab),
        root,
    );
    let resize_doc = key.clone();
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gui(GuiMsg::CompareResize {
                    doc: resize_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let title_label = ui.add(
        root,
        Label::new(title.as_str())
            .show_accel_char(false)
            .bold(true)
            .font_size(11)
            .bounds(12, 6, 420, 19),
    );
    let detail = ui.add(
        root,
        Label::new("The current design beside the built-in client default.")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(12, 26, 520, 15),
    );
    let current_label = ui.add(
        root,
        Label::new("Current")
            .show_accel_char(false)
            .bounds(12, 48, 200, 15),
    );
    let default_label = ui.add(
        root,
        Label::new("Client Default")
            .show_accel_char(false)
            .bounds(260, 48, 200, 15),
    );
    let current_canvas = ui.add(
        root,
        Canvas::new()
            .with_accessible_name("Current screen")
            .color(ui.scheme().window)
            .bounds(12, 68, 240, 180),
    );
    let default_canvas = ui.add(
        root,
        Canvas::new()
            .with_accessible_name("Client default screen")
            .color(ui.scheme().window)
            .bounds(260, 68, 240, 180),
    );
    let list = ui.add(
        root,
        ListView::new()
            .with_accessible_name("Differences")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(Column::new("Part").with_width(180))
            .column(Column::new("Property").with_width(120))
            .column(Column::new("Current").with_width(150))
            .column(Column::new("Client Default").with_width(150))
            .bounds(12, 260, 700, 200)
            .on_activate(|row| Msg::Gui(GuiMsg::CompareActivate(row))),
    );
    let mut doc = GuiCompareDoc {
        screen,
        width: 760,
        height: 500,
        title: title_label,
        detail,
        current_label,
        default_label,
        current_canvas,
        default_canvas,
        list,
        rows: Vec::new(),
        current_image: None,
        default_image: None,
    };
    layout(ui, &mut doc, 760, 500);
    refresh(ui, &mut doc, &project, source.as_ref());
    let mut document = crate::documents::Document::new(key.clone(), panel, None, None, None);
    document.preview = preview_tab;
    document.gui_compare = Some(doc);
    app.documents.push(document);
    ui.activate_panel(panel);
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

pub fn layout(ui: &mut Ui<Msg>, doc: &mut GuiCompareDoc, width: i32, height: i32) {
    let width = width.max(480);
    let height = height.max(320);
    doc.width = width;
    doc.height = height;
    let margin = 12;
    ui[doc.title].set_bounds(margin, 6, width - 24, 19);
    ui[doc.detail].set_bounds(margin, 26, width - 24, 15);
    let top = 48;
    let list_h = ((height - top - 40) / 3).clamp(110, 220);
    let canvas_h = (height - top - 15 - 10 - list_h - 12).max(120);
    let half = ((width - margin * 3) / 2).max(100);
    ui[doc.current_label].set_bounds(margin, top, half, 15);
    ui[doc.default_label].set_bounds(margin * 2 + half, top, half, 15);
    let canvas_y = top + 20;
    ui[doc.current_canvas].set_bounds(margin, canvas_y, half, canvas_h);
    ui[doc.default_canvas].set_bounds(margin * 2 + half, canvas_y, half, canvas_h);
    let list_y = canvas_y + canvas_h + 12;
    ui[doc.list].set_bounds(margin, list_y, width - margin * 2, list_h.max(80));
    let col = ((width - margin * 2) / 4).max(60);
    ui[doc.list].set_column_width(0, col);
    ui[doc.list].set_column_width(1, col);
    ui[doc.list].set_column_width(2, col);
    ui[doc.list].set_column_width(3, col);
}

fn draw_preview(
    ui: &mut Ui<Msg>,
    canvas: Handle<Canvas<Msg>>,
    image: Option<Image>,
    width: i32,
    height: i32,
) {
    let scheme = ui.scheme().clone();
    let size = ui
        .widget_rect(canvas)
        .map(|rect| (rect.width, rect.height))
        .unwrap_or((width, height));
    ui[canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(Rect::new(0, 0, size.0, size.1), scheme.window);
        let Some(image) = &image else {
            d.text(Point::new(8, 8), "No preview", scheme.gray_text);
            return;
        };
        let (iw, ih) = (image.width() as i32, image.height() as i32);
        if iw <= 0 || ih <= 0 {
            return;
        }
        let scale = ((size.0 - 8) as f64 / iw as f64)
            .min((size.1 - 8) as f64 / ih as f64)
            .max(0.05);
        let dw = ((iw as f64 * scale) as i32).max(1);
        let dh = ((ih as f64 * scale) as i32).max(1);
        let x = (size.0 - dw) / 2;
        let y = (size.1 - dh) / 2;
        d.image_stretched(Rect::new(x, y, dw, dh), image);
        d.frame_rect(Rect::new(x, y, dw, dh), scheme.button_shadow);
    });
}

pub fn refresh(
    ui: &mut Ui<Msg>,
    doc: &mut GuiCompareDoc,
    project: &Project,
    source: Option<&AppBitmapSource>,
) {
    let data = project.gui_data();
    let builtin = gui::builtin_for_preset(&project.manifest.preset);
    let current_screen = data.screens.get(&doc.screen).cloned();
    let default_screen = builtin.screens.get(&doc.screen).cloned();
    let current_image = match (source, current_screen.as_ref()) {
        (Some(source), Some(_)) => {
            let preview = preview_for(&data, &doc.screen);
            render::render_screen(&data, project, source, &doc.screen, &preview)
        }
        _ => None,
    };
    let default_image = match (source, default_screen.as_ref()) {
        (Some(source), Some(_)) => {
            let preview = preview_for(builtin, &doc.screen);
            render::render_screen(builtin, project, source, &doc.screen, &preview)
        }
        _ => None,
    };
    doc.current_image = current_image;
    doc.default_image = default_image;
    doc.rows = match (&current_screen, &default_screen) {
        (Some(current), Some(default)) => build_rows(&data, current, default),
        (Some(current), None) => build_rows(
            &data,
            current,
            &Screen {
                key: doc.screen.clone(),
                name: current.name.clone(),
                kind: current.kind,
                rect: current.rect,
                draggable: None,
                layer: current.layer,
                wheel: current.wheel,
                behind: current.behind.clone(),
                closes: Vec::new(),
                pages: Vec::new(),
                when: Vec::new(),
                follow: None,
                layouts: Vec::new(),
                elements: Vec::new(),
                previews: Vec::new(),
            },
        ),
        (None, Some(default)) => build_rows(&data, default, default),
        (None, None) => Vec::new(),
    };
    let items: Vec<ListItem> = doc
        .rows
        .iter()
        .map(|row| {
            ListItem::new(row.part_name.clone())
                .subitem(row.property.clone())
                .subitem(row.current.clone())
                .subitem(row.default.clone())
        })
        .collect();
    let count = doc.rows.len();
    ui[doc.list].set_items(items);
    let detail = if count == 0 {
        "No differences from the client default.".to_owned()
    } else {
        format!("{count} differences from the client default.")
    };
    ui[doc.detail].set_caption(detail.clone());
    ui[doc.current_label].set_caption("Current");
    ui[doc.default_label].set_caption("Client Default");
    draw_preview(
        ui,
        doc.current_canvas,
        doc.current_image.clone(),
        doc.width,
        doc.height,
    );
    draw_preview(
        ui,
        doc.default_canvas,
        doc.default_image.clone(),
        doc.width,
        doc.height,
    );
}

pub fn activate(app: &mut App, ui: &mut Ui<Msg>, compare_key: &DocKey, row: usize) {
    let Some(document) = app
        .documents
        .iter()
        .find(|document| &document.key == compare_key)
    else {
        return;
    };
    let Some(doc) = document.gui_compare.as_ref() else {
        return;
    };
    let Some(row) = doc.rows.get(row) else {
        return;
    };
    let screen = doc.screen.clone();
    let part = row.part.clone();
    let key = DocKey::GuiScreen(screen);
    app.open_document(key.clone(), ui);
    if let Some(part) = part {
        crate::gui_doc::select_part(app, ui, &key, Some(part));
    }
}
