//! The Colors and Text Styles document: every theme color and text style,
//! what uses each of them, and editing/resetting the theme overlay.

use std::sync::OnceLock;

use bevel::{
    Align, Button, Canvas, Color, Column, Drawing, Font, GroupBox, Handle, Image, ImageList, Label,
    ListItem, ListView, ListViewStyle, Panel, Point, PropertyGrid, PropertyId, PropertyRow,
    Rect as BevelRect, Ui, Value as PropValue,
};
use eostudio_core::gui::{self, GuiData};
use eostudio_core::project::Project;

use crate::app::App;
use crate::documents::DocKey;
use crate::msg::{GuiMsg, Msg};
use crate::shell::status;

const COLOR_PROP_ID: u32 = 1;
const COLOR_HEX_ID: u32 = 2;
const STYLE_FACE_ID: u32 = 10;
const STYLE_SIZE_ID: u32 = 11;
const STYLE_COLOR_ID: u32 = 12;
const STYLE_UNDERLINE_ID: u32 = 13;

#[derive(Debug)]
pub struct GuiThemeDoc {
    pub width: i32,
    pub height: i32,
    pub title: Handle<Label>,
    pub detail: Handle<Label>,
    pub reset_button: Handle<Button<Msg>>,
    pub colors_group: Handle<GroupBox>,
    pub colors_list: Handle<ListView<Msg>>,
    pub styles_group: Handle<GroupBox>,
    pub styles_list: Handle<ListView<Msg>>,
    pub detail_group: Handle<GroupBox>,
    pub props: Handle<PropertyGrid<Msg>>,
    pub sample_canvas: Handle<Canvas<Msg>>,
    pub usage_list: Handle<ListView<Msg>>,
    pub usage_targets: Vec<crate::gui_doc::content::Usage>,
    pub selected_color: Option<usize>,
    pub selected_style: Option<usize>,
    pub color_keys: Vec<String>,
    pub style_keys: Vec<String>,
}

fn prettify(key: &str) -> String {
    let spaced = key.replace(['-', '_'], " ");
    crate::display::title_case_label(&spaced)
}

fn hex_color(hex: &str) -> Color {
    let text = hex.strip_prefix('#').unwrap_or(hex);
    if text.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&text[0..2], 16),
            u8::from_str_radix(&text[2..4], 16),
            u8::from_str_radix(&text[4..6], 16),
        )
    {
        return Color::rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
    }
    Color::rgb(0)
}

fn color_hex(data: &GuiData, color: &str) -> String {
    if color.starts_with('#') {
        color.to_lowercase()
    } else {
        data.theme
            .colors
            .get(color)
            .cloned()
            .unwrap_or_else(|| "#000000".to_owned())
    }
}

fn color_usage_targets(data: &GuiData, color: &str) -> Vec<crate::gui_doc::content::Usage> {
    let mut out = Vec::new();
    for (key, style) in &data.theme.styles {
        if style.color == color {
            out.push(crate::gui_doc::content::Usage {
                label: format!("Text style: {}", prettify(key)),
                doc: DocKey::GuiTheme,
                part: None,
            });
        }
    }
    let mut screens: Vec<&gui::Screen> = data.screens.values().collect();
    screens.sort_by(|a, b| a.name.cmp(&b.name));
    for screen in screens {
        for element in &screen.elements {
            if element.color.as_deref() == Some(color) {
                let part = if element.name.trim().is_empty() {
                    prettify(&element.id)
                } else {
                    element.name.clone()
                };
                out.push(crate::gui_doc::content::Usage {
                    label: format!("{} - {part}", screen.name),
                    doc: DocKey::GuiScreen(screen.key.clone()),
                    part: Some(element.id.clone()),
                });
            }
        }
    }
    out.sort_by_key(|usage| usage.label.to_lowercase());
    out.dedup_by(|a, b| a.label == b.label);
    out
}

fn style_usage_targets(data: &GuiData, style: &str) -> Vec<crate::gui_doc::content::Usage> {
    let mut out = Vec::new();
    let mut screens: Vec<&gui::Screen> = data.screens.values().collect();
    screens.sort_by(|a, b| a.name.cmp(&b.name));
    for screen in screens {
        for element in &screen.elements {
            if element.style.as_deref() == Some(style) {
                let part = if element.name.trim().is_empty() {
                    prettify(&element.id)
                } else {
                    element.name.clone()
                };
                out.push(crate::gui_doc::content::Usage {
                    label: format!("{} - {part}", screen.name),
                    doc: DocKey::GuiScreen(screen.key.clone()),
                    part: Some(element.id.clone()),
                });
            }
        }
    }
    out
}

/// Builds the Colors and Text Styles document body inside `root`.
pub fn build_theme_document(ui: &mut Ui<Msg>, root: Handle<Panel>, key: &DocKey) -> GuiThemeDoc {
    let doc_key = key.clone();
    let resize_doc = doc_key.clone();
    ui.add(
        root,
        bevel::Canvas::new()
            .align(Align::Client)
            .bounds(0, 0, 1, 1)
            .on_resize(move |size| {
                Msg::Gui(GuiMsg::ThemeResize {
                    doc: resize_doc.clone(),
                    width: size.width,
                    height: size.height,
                })
            }),
    );
    let title = ui.add(
        root,
        Label::new("Colors and Text Styles")
            .show_accel_char(false)
            .bold(true)
            .font_size(11)
            .bounds(12, 6, 400, 19),
    );
    let detail = ui.add(
        root,
        Label::new("The theme colors and text styles used by the interface screens.")
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(12, 26, 520, 15),
    );
    let reset_button = ui.add(
        root,
        Button::new("Reset to Client Default")
            .accessible_name("Reset Colors and Text Styles to Client Default")
            .hint("Remove the project's theme file and use the built-in one again")
            .bounds(540, 10, 160, 23)
            .on_click(Msg::Gui(GuiMsg::ThemeReset {
                doc: doc_key.clone(),
            })),
    );
    let colors_group = ui.add(root, GroupBox::new("Colors").bounds(12, 50, 300, 230));
    let colors_list = ui.add(
        colors_group,
        ListView::new()
            .accessible_name("Theme colors")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .images(ImageList::new(14, 14))
            .column(Column::new("Name").width(120))
            .column(Column::new("Color").width(86))
            .column(Column::new("Used By").width(76))
            .bounds(8, 18, 284, 204)
            .on_change(|row| Msg::Gui(GuiMsg::ThemeSelectColor(row.unwrap_or(0)))),
    );
    let styles_group = ui.add(root, GroupBox::new("Text Styles").bounds(12, 290, 300, 230));
    let styles_list = ui.add(
        styles_group,
        ListView::new()
            .accessible_name("Text styles")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .images(ImageList::new(14, 14))
            .column(Column::new("Style").width(96))
            .column(Column::new("Face").width(74))
            .column(Column::new("Size").width(34))
            .column(Column::new("Color").width(76))
            .bounds(8, 18, 284, 204)
            .on_change(|row| Msg::Gui(GuiMsg::ThemeSelectStyle(row.unwrap_or(0)))),
    );
    let detail_group = ui.add(root, GroupBox::new("Selected").bounds(324, 50, 360, 470));
    let change_doc = doc_key.clone();
    let activate_doc = doc_key.clone();
    let props = ui.add(
        detail_group,
        PropertyGrid::new()
            .description(true)
            .bounds(8, 18, 344, 150)
            .on_change(move |id, value| {
                Msg::Gui(GuiMsg::ThemePropertyChange {
                    doc: change_doc.clone(),
                    id,
                    value,
                })
            })
            .on_activate(move |id| {
                Msg::Gui(GuiMsg::ThemePropertyActivate {
                    doc: activate_doc.clone(),
                    id,
                })
            }),
    );
    let sample_canvas = ui.add(
        detail_group,
        Canvas::new()
            .accessible_name("Style sample")
            .color(ui.scheme().window)
            .bounds(8, 166, 344, 60),
    );
    let usage_list = ui.add(
        detail_group,
        ListView::new()
            .accessible_name("Used By")
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .column(Column::new("Used By").width(328))
            .bounds(8, 232, 344, 230)
            .on_activate(|row| Msg::Gui(GuiMsg::ThemeUsageActivate(row))),
    );
    GuiThemeDoc {
        width: 720,
        height: 540,
        title,
        detail,
        reset_button,
        colors_group,
        colors_list,
        styles_group,
        styles_list,
        detail_group,
        props,
        sample_canvas,
        usage_list,
        usage_targets: Vec::new(),
        selected_color: None,
        selected_style: None,
        color_keys: Vec::new(),
        style_keys: Vec::new(),
    }
}

/// Lays out the Colors and Text Styles document for the current size.
pub fn layout_theme_doc(ui: &mut Ui<Msg>, doc: &mut GuiThemeDoc, width: i32, height: i32) {
    let width = width.max(520);
    let height = height.max(360);
    doc.width = width;
    doc.height = height;
    let header = 42;
    let top = header + 6;
    let body_h = (height - top - 10).max(200);
    let left_w = ((width * 40) / 100).clamp(280, 360);
    let right_w = (width - left_w - 32).max(220);
    let left_x = 12;
    ui[doc.title].set_bounds(12, 6, left_w, 19);
    ui[doc.detail].set_bounds(12, 26, (width - 190).max(200), 15);
    ui[doc.reset_button].set_bounds(width - 12 - 160, 10, 160, 23);
    let colors_h = ((body_h - 8) / 2).max(100);
    let styles_h = (body_h - colors_h - 8).max(100);
    ui[doc.colors_group].set_bounds(left_x, top, left_w, colors_h);
    ui[doc.colors_list].set_bounds(8, 18, left_w - 16, colors_h - 26);
    ui[doc.styles_group].set_bounds(left_x, top + colors_h + 8, left_w, styles_h);
    ui[doc.styles_list].set_bounds(8, 18, left_w - 16, styles_h - 26);
    let right_x = left_x + left_w + 12;
    ui[doc.detail_group].set_bounds(right_x, top, right_w, body_h);
    let inner_w = (right_w - 16).max(120);
    let props_h = 146;
    ui[doc.props].set_bounds(8, 18, inner_w, props_h);
    let sample_y = 18 + props_h + 4;
    ui[doc.sample_canvas].set_bounds(8, sample_y, inner_w, 60);
    let usage_y = sample_y + 64;
    ui[doc.usage_list].set_bounds(8, usage_y, inner_w, (body_h - usage_y - 8).max(60));
    let list_w = (left_w - 16).max(80);
    let usable = (list_w - 20).max(80);
    let color_columns = [usable * 40 / 100, usable * 34 / 100, usable * 26 / 100];
    for (index, width) in color_columns.into_iter().enumerate() {
        ui[doc.colors_list].set_column_width(index, width.max(36));
    }
    let style_columns = [
        usable * 28 / 100,
        usable * 24 / 100,
        usable * 12 / 100,
        usable * 36 / 100,
    ];
    for (index, width) in style_columns.into_iter().enumerate() {
        ui[doc.styles_list].set_column_width(index, width.max(30));
    }
    ui[doc.usage_list].set_column_width(0, inner_w.saturating_sub(24).max(80));
    ui[doc.props].set_name_width((inner_w / 3).clamp(90, 170));
}

fn selected_color_key(doc: &GuiThemeDoc) -> Option<String> {
    doc.selected_color
        .and_then(|index| doc.color_keys.get(index))
        .cloned()
}

fn selected_style_key(doc: &GuiThemeDoc) -> Option<String> {
    doc.selected_style
        .and_then(|index| doc.style_keys.get(index))
        .cloned()
}

fn property_rows(
    data: &GuiData,
    color_key: Option<&str>,
    style_key: Option<&str>,
) -> Vec<PropertyRow> {
    if let Some(key) = color_key
        && let Some(hex) = data.theme.colors.get(key)
    {
        let palette: Vec<(String, Color)> = data
            .theme
            .colors
            .iter()
            .map(|(name, value)| (prettify(name), hex_color(value)))
            .collect();
        let uses = color_usage_targets(data, key).len();
        return vec![
            PropertyRow::read_only("Name", prettify(key))
                .description("The theme color's name in the interface data."),
            PropertyRow::color("Color", hex_color(hex))
                .id(PropertyId::new(COLOR_PROP_ID))
                .color_name(prettify(key))
                .palette(palette)
                .dialog()
                .description("Pick a fixed color for this theme color.")
                .changed(true),
            PropertyRow::text("Color Text", hex)
                .id(PropertyId::new(COLOR_HEX_ID))
                .description("The color as #rrggbb."),
            PropertyRow::read_only(
                "Used By",
                if uses == 1 {
                    "1 place".to_owned()
                } else {
                    format!("{uses} places")
                },
            )
            .description("The screens and styles that use this color."),
        ];
    }
    if let Some(key) = style_key
        && let Some(style) = data.theme.styles.get(key)
    {
        let palette: Vec<(String, Color)> = data
            .theme
            .colors
            .iter()
            .map(|(name, value)| (prettify(name), hex_color(value)))
            .collect();
        let current_color = color_hex(data, &style.color);
        return vec![
            PropertyRow::read_only("Name", prettify(key))
                .description("The text style's name in the interface data."),
            PropertyRow::text("Face", style.face.clone())
                .id(PropertyId::new(STYLE_FACE_ID))
                .description("Font face: MS Sans Serif or Arial."),
            PropertyRow::integer("Size", style.size, 4, 72)
                .id(PropertyId::new(STYLE_SIZE_ID))
                .spin()
                .description("Point size."),
            PropertyRow::color("Color", hex_color(&current_color))
                .id(PropertyId::new(STYLE_COLOR_ID))
                .color_name(prettify(&style.color))
                .palette(palette)
                .dialog()
                .description("Text color, either a theme color or a fixed color."),
            PropertyRow::bool("Underline", style.underline)
                .id(PropertyId::new(STYLE_UNDERLINE_ID))
                .description("Underline the text."),
        ];
    }
    vec![
        PropertyRow::read_only(
            "Nothing selected",
            "Pick a color or a text style from the lists.",
        )
        .description("The list on the right shows every screen and part that uses it."),
    ]
}

/// Refreshes the lists, properties and usage list from the project's theme.
pub fn refresh_theme_doc(ui: &mut Ui<Msg>, doc: &mut GuiThemeDoc, project: &Project) {
    let data = project.gui_data();
    if doc.selected_color.is_none() && !data.theme.colors.is_empty() {
        doc.selected_color = Some(0);
    }
    if doc.selected_style.is_none() && !data.theme.styles.is_empty() {
        doc.selected_style = Some(0);
    }
    doc.color_keys = data.theme.colors.keys().cloned().collect();
    doc.style_keys = data.theme.styles.keys().cloned().collect();
    if doc
        .selected_color
        .is_some_and(|index| index >= doc.color_keys.len())
    {
        doc.selected_color = (!doc.color_keys.is_empty()).then_some(0);
    }
    if doc
        .selected_style
        .is_some_and(|index| index >= doc.style_keys.len())
    {
        doc.selected_style = (!doc.style_keys.is_empty()).then_some(0);
    }
    let mut color_images = ImageList::new(14, 14);
    let color_rows: Vec<ListItem> = data
        .theme
        .colors
        .iter()
        .map(|(key, hex)| {
            let uses = color_usage_targets(&data, key).len();
            let index = color_images.push(swatch_image(hex_color(hex)));
            ListItem::new(prettify(key))
                .subitem(hex.to_uppercase())
                .subitem(if uses == 1 {
                    "1 place".to_owned()
                } else {
                    format!("{uses} places")
                })
                .subitem_image(1, index)
        })
        .collect();
    ui[doc.colors_list].set_images(color_images);
    ui[doc.colors_list].set_items(color_rows);
    ui[doc.colors_list].select(doc.selected_color);
    let mut style_images = ImageList::new(14, 14);
    let style_rows: Vec<ListItem> = data
        .theme
        .styles
        .iter()
        .map(|(key, style)| {
            let color = if style.color.starts_with('#') {
                style.color.to_uppercase()
            } else {
                prettify(&style.color)
            };
            let index = style_images.push(swatch_image(hex_color(&color_hex(&data, &style.color))));
            ListItem::new(prettify(key))
                .subitem(style.face.clone())
                .subitem(style.size.to_string())
                .subitem(color)
                .subitem_image(3, index)
        })
        .collect();
    ui[doc.styles_list].set_images(style_images);
    ui[doc.styles_list].set_items(style_rows);
    ui[doc.styles_list].select(doc.selected_style);
    let color_key = selected_color_key(doc);
    let style_key = selected_style_key(doc);
    let rows = property_rows(&data, color_key.as_deref(), style_key.as_deref());
    ui[doc.props].set_rows(rows);
    ui[doc.reset_button].set_enabled(project.gui.theme.is_some());
    doc.usage_targets = if let Some(key) = color_key.as_deref() {
        color_usage_targets(&data, key)
    } else if let Some(key) = style_key.as_deref() {
        style_usage_targets(&data, key)
    } else {
        Vec::new()
    };
    let usages: Vec<ListItem> = doc
        .usage_targets
        .iter()
        .map(|usage| ListItem::new(usage.label.clone()))
        .collect();
    ui[doc.usage_list].set_items(usages);
    draw_theme_sample(ui, doc, &data, color_key.as_deref(), style_key.as_deref());
}

pub(crate) fn swatch_image(color: Color) -> Image {
    let size = 14u32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let edge = x == 0 || y == 0 || x == size - 1 || y == size - 1;
            let inner = x == 1 && y == 1;
            let (r, g, b) = if edge {
                (48, 48, 48)
            } else if inner {
                (255, 255, 255)
            } else {
                (color.r, color.g, color.b)
            };
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Image::from_rgba(size, size, rgba).expect("valid swatch image")
}

static SAMPLE_FONTS: OnceLock<(Option<Font>, Option<Font>)> = OnceLock::new();

fn sample_fonts() -> &'static (Option<Font>, Option<Font>) {
    SAMPLE_FONTS.get_or_init(|| {
        (
            Font::from_bytes(crate::fonts::FALLBACK).ok(),
            Font::from_bytes(crate::fonts::UI_SANS).ok(),
        )
    })
}

fn draw_theme_sample(
    ui: &mut Ui<Msg>,
    doc: &GuiThemeDoc,
    data: &GuiData,
    color_key: Option<&str>,
    style_key: Option<&str>,
) {
    let scheme = ui.scheme().clone();
    let dark = scheme.is_dark();
    let style = style_key
        .and_then(|key| data.theme.styles.get(key))
        .cloned();
    let color_value = color_key
        .and_then(|key| data.theme.colors.get(key))
        .cloned();
    let fonts = sample_fonts();
    let font = if style
        .as_ref()
        .is_some_and(|style| style.face.to_lowercase().contains("arial"))
    {
        fonts.1.clone()
    } else {
        fonts.0.clone()
    };
    let canvas = doc.sample_canvas;
    let width = ui.widget_rect(canvas).map(|rect| rect.width).unwrap_or(340);
    let height = ui.widget_rect(canvas).map(|rect| rect.height).unwrap_or(60);
    ui[canvas].draw(move |d: &mut Drawing| {
        d.fill_rect(BevelRect::new(0, 0, width, height), scheme.window);
        d.frame_rect(BevelRect::new(0, 0, width, height), scheme.button_shadow);
        if let Some(style) = &style {
            let fill = hex_color(&color_hex(data, &style.color));
            d.fill_rect(BevelRect::new(8, 8, 18, 18), fill);
            d.frame_rect(
                BevelRect::new(8, 8, 18, 18),
                if dark {
                    Color::rgb(0xc0c0c0)
                } else {
                    Color::rgb(0x303030)
                },
            );
            d.text(
                Point::new(32, 10),
                format!("{} \u{00b7} {} pt", style.face, style.size),
                scheme.gray_text,
            );
            let sample = "Sample Text 123";
            if let Some(font) = &font {
                d.text_with(
                    Point::new(10, 32),
                    sample,
                    fill,
                    font,
                    style.size.clamp(5, 48) as u16,
                    false,
                );
                if style.underline {
                    let width =
                        (sample.chars().count() as i32 * (style.size * 5 / 10).max(4)).max(20);
                    d.line(
                        Point::new(10, 33 + style.size),
                        Point::new(10 + width, 33 + style.size),
                        fill,
                    );
                }
            } else {
                d.text(Point::new(10, 34), sample, fill);
            }
        } else if let Some(hex) = color_value {
            let fill = hex_color(&hex);
            d.fill_rect(BevelRect::new(10, 14, 46, 30), fill);
            d.frame_rect(
                BevelRect::new(10, 14, 46, 30),
                if dark {
                    Color::rgb(0xd0d0d0)
                } else {
                    Color::rgb(0x303030)
                },
            );
            let label = color_key.map(prettify).unwrap_or_default();
            d.text(Point::new(68, 16), label, scheme.window_text);
            d.text(Point::new(68, 32), hex.to_uppercase(), scheme.gray_text);
        } else {
            d.text(
                Point::new(10, 20),
                "Pick a color or text style.",
                scheme.gray_text,
            );
        }
    });
}

/// Opens the chosen Used By place.
pub(crate) fn activate_usage(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, row: usize) {
    let Some(usage) = app
        .documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui_theme.as_ref())
        .and_then(|doc| doc.usage_targets.get(row))
        .cloned()
    else {
        return;
    };
    if let DocKey::GuiScreen(_) = &usage.doc {
        let doc = usage.doc.clone();
        app.open_document(doc.clone(), ui);
        if let Some(part) = usage.part {
            crate::gui_doc::select_part(app, ui, &doc, Some(part));
        }
    } else if matches!(usage.doc, DocKey::GuiMessages) {
        let doc = DocKey::GuiMessages;
        app.open_document(doc, ui);
    }
}

/// Opens the Colors and Text Styles document tab.
pub(crate) fn open_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, preview_tab: bool) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let title = crate::documents::document_title(Some(&project), key);
    let id = key.panel_id();
    let root = Panel::new().bevel_outer(bevel::Bevel::None);
    let (panel, root) = ui.dock_document(
        app.dock,
        bevel::DockPanel::new(title.as_str())
            .id(id)
            .hint("gui/theme.toml")
            .preview(preview_tab),
        root,
    );
    let mut doc = build_theme_document(ui, root, key);
    layout_theme_doc(ui, &mut doc, 720, 540);
    refresh_theme_doc(ui, &mut doc, &project);
    let mut document = crate::documents::Document::new(key.clone(), panel, None, None, None);
    document.preview = preview_tab;
    document.gui_theme = Some(doc);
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

fn theme_doc<'a>(app: &'a App, key: &DocKey) -> Option<&'a GuiThemeDoc> {
    app.documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.gui_theme.as_ref())
}

fn apply_theme_text(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    label: &str,
    update: impl FnOnce(&mut GuiData),
) {
    let result = app.edit_project(
        |project, _refs| -> Result<Vec<crate::gui_doc::GuiFileChange>, String> {
            let before = project.gui.file_toml("theme.toml");
            let mut data = project.gui_data();
            update(&mut data);
            let after = Some(gui::write::write_theme(&data.theme));
            if before == after {
                return Ok(Vec::new());
            }
            if let Some(text) = &after {
                project
                    .set_gui_file("theme.toml", text)
                    .map_err(|error| error.to_string())?;
            }
            Ok(vec![crate::gui_doc::GuiFileChange {
                relative: "theme.toml".to_owned(),
                before,
                after,
            }])
        },
    );
    match result {
        Some(Ok(files)) if files.is_empty() => {}
        Some(Ok(files)) => {
            crate::gui_doc::record_history_and_refresh(app, ui, key, label, files, false);
        }
        Some(Err(error)) => status::set_message(ui, app.status, error),
        None => {}
    }
}

pub fn change_color(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, color: &str, value: &str) {
    let value = value.trim();
    if !(value.starts_with('#')
        && value.len() == 7
        && value[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
    {
        status::set_message(ui, app.status, "A color must look like #rrggbb");
        return;
    }
    let value = value.to_lowercase();
    let color = color.to_owned();
    apply_theme_text(app, ui, key, "Change Theme Color", move |data| {
        data.theme.colors.insert(color, value);
    });
}

pub fn change_style(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    style_key: &str,
    field: u8,
    value: &str,
) {
    let style_key = style_key.to_owned();
    let value = value.to_owned();
    apply_theme_text(app, ui, key, "Change Text Style", move |data| {
        let Some(style) = data.theme.styles.get_mut(&style_key) else {
            return;
        };
        match field {
            0 => style.face = value,
            1 => {
                if let Ok(size) = value.parse::<i32>() {
                    style.size = size.clamp(4, 72);
                }
            }
            2 => {
                let value = value.trim().to_lowercase();
                style.color = if value.starts_with('#') {
                    value
                } else {
                    data.theme
                        .colors
                        .iter()
                        .find(|(name, hex)| *name == &value || hex.to_lowercase() == value)
                        .map(|(name, _)| name.clone())
                        .unwrap_or(value)
                };
            }
            3 => style.underline = value == "true" || value == "True",
            _ => {}
        }
    });
}

pub fn property_change(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    id: PropertyId,
    value: PropValue,
) {
    let Some(doc) = theme_doc(app, key) else {
        return;
    };
    let color_key = selected_color_key(doc);
    let style_key = selected_style_key(doc);
    let data = match app.open.as_ref() {
        Some(open) => open.project.gui_data(),
        None => return,
    };
    match id.get() {
        COLOR_PROP_ID | STYLE_COLOR_ID => {
            let Some(color) = value.as_color() else {
                return;
            };
            let hex = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
            if id.get() == COLOR_PROP_ID {
                if let Some(color_key) = color_key {
                    change_color(app, ui, key, &color_key, &hex);
                }
            } else if let Some(style_key) = style_key {
                // Prefer a theme color name when the picked color is one.
                let named = data
                    .theme
                    .colors
                    .iter()
                    .find(|(_, value)| value.to_lowercase() == hex)
                    .map(|(name, _)| name.clone())
                    .unwrap_or(hex);
                change_style(app, ui, key, &style_key, 2, &named);
            }
        }
        COLOR_HEX_ID => {
            if let (Some(color_key), Some(text)) = (color_key, value.as_text()) {
                change_color(app, ui, key, &color_key, text);
            }
        }
        STYLE_FACE_ID => {
            if let (Some(style_key), Some(text)) = (style_key, value.as_text()) {
                change_style(app, ui, key, &style_key, 0, text);
            }
        }
        STYLE_SIZE_ID => {
            if let (Some(style_key), Some(size)) = (style_key, value.as_integer()) {
                change_style(app, ui, key, &style_key, 1, &size.to_string());
            }
        }
        STYLE_UNDERLINE_ID => {
            if let (Some(style_key), Some(flag)) = (style_key, value.as_bool()) {
                change_style(
                    app,
                    ui,
                    key,
                    &style_key,
                    3,
                    if flag { "true" } else { "false" },
                );
            }
        }
        _ => {}
    }
}

pub fn property_activate(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, id: PropertyId) {
    if id.get() != COLOR_PROP_ID && id.get() != STYLE_COLOR_ID {
        return;
    }
    let Some(doc) = theme_doc(app, key) else {
        return;
    };
    let data = match app.open.as_ref() {
        Some(open) => open.project.gui_data(),
        None => return,
    };
    let current = if id.get() == COLOR_PROP_ID {
        selected_color_key(doc)
            .and_then(|color| data.theme.colors.get(&color).cloned())
            .unwrap_or_else(|| "#000000".to_owned())
    } else {
        selected_style_key(doc)
            .and_then(|style| data.theme.styles.get(&style))
            .map(|style| color_hex(&data, &style.color))
            .unwrap_or_else(|| "#000000".to_owned())
    };
    let initial = hex_color(&current);
    let target = if id.get() == COLOR_PROP_ID {
        selected_color_key(doc).unwrap_or_default()
    } else {
        selected_style_key(doc)
            .map(|style| format!("style:{style}"))
            .unwrap_or_default()
    };
    let doc_key = key.clone();
    ui.color_dialog(app.form, initial, move |picked| {
        Msg::Gui(GuiMsg::ThemeColorPicked {
            doc: doc_key.clone(),
            color: target.clone(),
            picked,
        })
    });
}

pub fn reset_theme(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(before) = app
        .open
        .as_ref()
        .and_then(|open| open.project.gui.file_toml("theme.toml"))
    else {
        status::set_message(
            ui,
            app.status,
            "The theme already matches the client default",
        );
        return;
    };
    let applied = app
        .edit_project(|project, _refs| {
            project.remove_gui_file("theme.toml");
            project.recompute_dirty();
        })
        .is_some();
    if !applied {
        return;
    }
    crate::gui_doc::record_history_and_refresh(
        app,
        ui,
        key,
        "Reset Colors and Text Styles",
        vec![crate::gui_doc::GuiFileChange {
            relative: "theme.toml".to_owned(),
            before: Some(before),
            after: None,
        }],
        false,
    );
    status::set_message(
        ui,
        app.status,
        "Reset Colors and Text Styles to the client default",
    );
}
