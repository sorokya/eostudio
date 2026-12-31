//! Schema: Maps "Layers" page: picture layers, tile types and objects in
//! plain language (r12).
//!
//! The page has a left list of every layer in drawing order and a right pane
//! with the selected layer's settings. New code lives here so the large
//! schema editor module only needs small hooks.

use bevel::{
    BorderStyle, Button, CheckBox, Color, ColorRole, ComboBox, ComboStyle, Edit, FormId, Grid,
    GridColumn, GroupBox, Handle, Image, ImageList, ImageView, Label, ListItem, ListView, Memo,
    ModalResult, ScrollBars, ScrollBox, SpinEdit, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::map_model::{GraphicLayer, GraphicRow, GraphicTile, MapDocument};
use eostudio_core::project::Project;
use eostudio_core::schema::{
    Anchor, AnimationRule, DrawPass, EntityLayerDef, FieldRef, FieldType, GraphicLayerDef, Schema,
};
use eostudio_core::schema_edit::{
    SchemaCommand, SchemaEditError, SchemaFieldPath, entity_field_is_stored, layer_is_stored,
    map_layout_format, maps_using_entity_layer, maps_using_graphic_layer, next_tile_type_value,
};

use super::{
    FIELD_COL_BOUNDS, FIELD_COL_COUNT, FIELD_COL_DEFAULT, FIELD_COL_GROUP, FIELD_COL_LABEL,
    FIELD_COL_NAME, FIELD_COL_REF, FIELD_COL_ROLES, FIELD_COL_STORED, FIELD_COL_TOOLTIP,
    FIELD_COL_TYPE, FIELD_COL_WIDGET, FieldRowMeta, SchemaDoc, field_group_options,
    field_ref_display, field_store_options, field_table_options, field_type_display,
    field_type_options, flatten_fields, format_default, format_field_bounds, format_roles,
    parse_default, parse_ref, parse_roles, parse_type_change, schema_doc_mut,
};
use crate::app::App;
use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::gui_doc::theme::swatch_image;
use crate::msg::{Msg, SchemaDetailKey, SchemaLayerAction, SchemaMsg};
use crate::shell::status;

/// Hidden internal message used by the Layers page.
pub(crate) enum LayerMsg {
    Select(usize),
    Setting {
        key: String,
        value: String,
    },
    Action(SchemaLayerAction),
    FieldSelect(usize),
    FieldCell {
        row: usize,
        col: usize,
        text: String,
    },
    FieldDetail {
        key: SchemaDetailKey,
        text: String,
    },
    DialogOption {
        key: String,
        value: String,
    },
    DialogResult(ModalResult),
    TileCell {
        row: usize,
        col: usize,
        text: String,
    },
    TileSelect {
        row: usize,
        col: usize,
    },
    SymbolSelect {
        row: Option<usize>,
    },
    SymbolLetter {
        text: String,
    },
    SymbolResult(ModalResult),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LayerKind {
    Picture,
    TileTypes,
    Objects,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LayerRef {
    pub(crate) kind: LayerKind,
    pub(crate) key: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogKind {
    Picture,
    Objects,
    TileType,
}

pub(crate) struct LayerDialog {
    pub(crate) kind: DialogKind,
    #[allow(dead_code)] // read by tests to assert focus lands in the name box
    pub(crate) name_edit: Handle<Edit<Msg>>,
    pub(crate) gfx_combo: Option<Handle<ComboBox<Msg>>>,
    pub(crate) number_spin: Option<Handle<SpinEdit<Msg>>>,
    pub(crate) color_btn: Option<Handle<Button<Msg>>>,
    pub(crate) symbol_btn: Option<Handle<Button<Msg>>>,
    pub(crate) error: Handle<Label>,
    pub(crate) ok: Handle<Button<Msg>>,
    pub(crate) name: String,
    pub(crate) gfx: String,
    pub(crate) gfx_options: Vec<(String, String)>,
    pub(crate) number: i64,
    pub(crate) color: String,
    pub(crate) symbol: String,
}

/// Pick-one-symbol modal for object markers and tile types.
pub(crate) struct SymbolDialog {
    pub(crate) form: FormId,
    pub(crate) target: String,
    pub(crate) object_mode: bool,
    pub(crate) color: String,
    pub(crate) list: Handle<ListView<Msg>>,
    pub(crate) letter_edit: Handle<Edit<Msg>>,
    pub(crate) error: Handle<Label>,
    pub(crate) selected: Option<usize>,
    pub(crate) letter: String,
}

/// State and widgets of the map Layers page.
pub(crate) struct LayersState {
    pub list: Handle<Grid<Msg>>,
    pub add_picture_btn: Handle<Button<Msg>>,
    pub add_objects_btn: Handle<Button<Msg>>,
    pub add_tile_btn: Handle<Button<Msg>>,
    pub remove_btn: Handle<Button<Msg>>,
    pub up_btn: Handle<Button<Msg>>,
    pub down_btn: Handle<Button<Msg>>,

    // Picture settings.
    pub(crate) pic_title: Handle<Label>,
    pub(crate) pic_name_label: Handle<Label>,
    pub(crate) pic_name_edit: Handle<Edit<Msg>>,
    pub(crate) pic_gfx_label: Handle<Label>,
    pub(crate) pic_gfx_combo: Handle<ComboBox<Msg>>,
    pub(crate) pic_gfx_options: Vec<(String, String)>,
    pub(crate) pic_pass_label: Handle<Label>,
    pub(crate) pic_pass_combo: Handle<ComboBox<Msg>>,
    pub(crate) pic_align_label: Handle<Label>,
    pub(crate) pic_align_combo: Handle<ComboBox<Msg>>,
    pub(crate) pic_offx_label: Handle<Label>,
    pub(crate) pic_offx_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_offy_label: Handle<Label>,
    pub(crate) pic_offy_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_opacity_label: Handle<Label>,
    pub(crate) pic_opacity_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_anim_label: Handle<Label>,
    pub(crate) pic_anim_combo: Handle<ComboBox<Msg>>,
    pub(crate) pic_sample_view: Handle<ImageView>,
    pub(crate) pic_sample_label: Handle<Label>,
    pub(crate) pic_adv_group: Handle<GroupBox>,
    pub(crate) pic_key_label: Handle<Label>,
    pub(crate) pic_key_edit: Handle<Edit<Msg>>,
    pub(crate) pic_order_label: Handle<Label>,
    pub(crate) pic_order_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_resoff_label: Handle<Label>,
    pub(crate) pic_resoff_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_celloff_label: Handle<Label>,
    pub(crate) pic_celloff_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_thresh_label: Handle<Label>,
    pub(crate) pic_thresh_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_frames_label: Handle<Label>,
    pub(crate) pic_frames_spin: Handle<SpinEdit<Msg>>,
    pub(crate) pic_fill_label: Handle<Label>,
    pub(crate) pic_fill_combo: Handle<ComboBox<Msg>>,
    pub(crate) pic_fill_options: Vec<(String, String)>,
    pub(crate) pic_icon_label: Handle<Label>,
    pub(crate) pic_icon_btn: Handle<Button<Msg>>,
    pub(crate) pic_icon_clear_btn: Handle<Button<Msg>>,
    pub(crate) pic_spechidden_check: Handle<CheckBox<Msg>>,
    pub(crate) pic_store_label: Handle<Label>,
    pub(crate) pic_store_combo: Handle<ComboBox<Msg>>,

    // Objects settings.
    pub(crate) obj_title: Handle<Label>,
    pub(crate) obj_name_label: Handle<Label>,
    pub(crate) obj_name_edit: Handle<Edit<Msg>>,
    pub(crate) obj_stack_check: Handle<CheckBox<Msg>>,
    pub(crate) obj_requires_label: Handle<Label>,
    pub(crate) obj_requires_combo: Handle<ComboBox<Msg>>,
    pub(crate) obj_requires_options: Vec<(String, String)>,
    pub(crate) obj_marker_color_label: Handle<Label>,
    pub(crate) obj_marker_color_btn: Handle<Button<Msg>>,
    pub(crate) obj_marker_glyph_label: Handle<Label>,
    pub(crate) obj_marker_glyph_btn: Handle<Button<Msg>>,
    pub(crate) obj_fields_grid: Handle<Grid<Msg>>,
    pub(crate) obj_addfield_btn: Handle<Button<Msg>>,
    pub(crate) obj_removefield_btn: Handle<Button<Msg>>,
    pub(crate) obj_detail_label: Handle<Label>,
    pub(crate) obj_detail_help: Handle<Memo<Msg>>,
    pub(crate) obj_adv_group: Handle<GroupBox>,
    pub(crate) obj_key_label: Handle<Label>,
    pub(crate) obj_key_edit: Handle<Edit<Msg>>,
    pub(crate) obj_store_label: Handle<Label>,
    pub(crate) obj_store_combo: Handle<ComboBox<Msg>>,

    // Tile types settings.
    pub(crate) tile_title: Handle<Label>,
    pub(crate) tile_hint: Handle<Label>,
    pub(crate) tile_grid: Handle<Grid<Msg>>,
    pub(crate) selected_tile: Option<usize>,

    pub rows: Vec<LayerRef>,
    pub selected: Option<LayerRef>,
    pub selected_field: Option<SchemaFieldPath>,
    pub last_added_field: Option<String>,
    pub(crate) field_rows: Vec<FieldRowMeta>,
    pub(crate) dialog: Option<LayerDialog>,
    pub(crate) symbol_dialog: Option<SymbolDialog>,
    pub(crate) bitmaps: Option<AppBitmapSource>,
}

impl std::fmt::Debug for LayersState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayersState")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

fn label(text: &str, bold: bool) -> Label {
    Label::new(text)
        .auto_size(false)
        .show_accel_char(false)
        .bold(bold)
}

fn setting_msg(doc: &DocKey, key: &str) -> impl Fn(String) -> Msg + 'static {
    let doc = doc.clone();
    let key = key.to_owned();
    move |value| {
        Msg::Schema(SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: key.clone(),
            value,
        })
    }
}

fn action_msg(doc: &DocKey, action: SchemaLayerAction) -> Msg {
    Msg::Schema(SchemaMsg::LayerAction {
        doc: doc.clone(),
        action,
    })
}

fn combo_values(
    doc: &DocKey,
    key: &str,
    values: Vec<String>,
) -> impl Fn(Option<usize>) -> Msg + 'static {
    let doc = doc.clone();
    let key = key.to_owned();
    move |row| {
        let value = row
            .and_then(|index| values.get(index).cloned())
            .unwrap_or_default();
        Msg::Schema(SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: key.clone(),
            value,
        })
    }
}

pub(crate) fn build(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    doc_key: &DocKey,
    project: &Project,
    schema: Option<&Schema>,
    bitmaps: Option<&AppBitmapSource>,
) -> LayersState {
    let button_text = ui.scheme().button_text;
    let list = ui.add(
        scroll,
        Grid::new()
            .with_accessible_name("Layers")
            .row_select(true)
            .hide_selection(false)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(8, 60, 216, 280)
            .column(GridColumn::new("Layer").with_width(126).read_only())
            .column(GridColumn::new("Kind").with_width(84).read_only())
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::LayerSelect {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let make_btn =
        |ui: &mut Ui<Msg>, caption: &str, action: SchemaLayerAction, x: i32, y: i32, w: i32| {
            ui.add(
                scroll,
                Button::new(caption)
                    .bounds(x, y, w, 22)
                    .on_click(action_msg(doc_key, action)),
            )
        };
    let add_picture_btn = make_btn(
        ui,
        "Add Picture Layer",
        SchemaLayerAction::AddPicture,
        8,
        4,
        126,
    );
    let add_objects_btn = make_btn(ui, "Add Objects", SchemaLayerAction::AddObjects, 138, 4, 86);
    let add_tile_btn = make_btn(
        ui,
        "Add Tile Type",
        SchemaLayerAction::AddTileType,
        8,
        30,
        96,
    );
    let remove_btn = make_btn(ui, "Remove", SchemaLayerAction::Remove, 108, 30, 60);
    let up_btn = make_btn(ui, "Up", SchemaLayerAction::Up, 8, 56, 44);
    let down_btn = make_btn(ui, "Down", SchemaLayerAction::Down, 56, 56, 56);

    // ---------------- Picture layer controls ----------------
    let pic_title = ui.add(scroll, label("Picture Layer", true).bounds(236, 4, 240, 16));
    let pic_name_label = ui.add(scroll, label("Name:", false).bounds(236, 28, 100, 14));
    let pic_name_edit = ui.add(
        scroll,
        Edit::new("")
            .with_accessible_name("Picture layer name")
            .with_hint("Name shown in the layer list and status bar")
            .bounds(350, 22, 240, 21)
            .on_change(setting_msg(doc_key, "name")),
    );
    let pic_gfx_label = ui.add(
        scroll,
        label("Graphics file:", false).bounds(236, 54, 110, 14),
    );
    let mut gfx_options: Vec<(String, String)> = Vec::new();
    let mut gfx_files: Vec<String> = (1..=26).map(|number| format!("gfx{number:03}")).collect();
    for file in project.gfx_file_names() {
        if !gfx_files.iter().any(|seen| seen == file) {
            gfx_files.push(file.to_owned());
        }
    }
    gfx_files.sort();
    for file in gfx_files {
        let name = project.gfx_display_name(&file);
        let name = if name.trim().is_empty() || name == file {
            eostudio_core::gfx_lib::library_name_or_file(&file).to_owned()
        } else {
            name
        };
        gfx_options.push((file, name));
    }
    let gfx_labels: Vec<String> = gfx_options.iter().map(|(_, label)| label.clone()).collect();
    let gfx_values: Vec<String> = gfx_options.iter().map(|(value, _)| value.clone()).collect();
    let pic_gfx_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Graphics file")
            .style(ComboStyle::DropDownList)
            .items(gfx_labels)
            .bounds(350, 48, 240, 21)
            .on_change(combo_values(doc_key, "gfx", gfx_values)),
    );
    let pic_pass_label = ui.add(scroll, label("Drawn:", false).bounds(236, 80, 110, 14));
    let pic_pass_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Drawn")
            .style(ComboStyle::DropDownList)
            .items([
                "Ground",
                "Shadow",
                "Behind and in front of characters",
                "Above everything",
            ])
            .bounds(350, 74, 240, 21)
            .on_change(combo_values(
                doc_key,
                "pass",
                vec![
                    "ground".to_owned(),
                    "shadow".to_owned(),
                    "row".to_owned(),
                    "overlay2".to_owned(),
                ],
            )),
    );
    let pic_align_label = ui.add(
        scroll,
        label("Position on tile:", false).bounds(236, 106, 110, 14),
    );
    let pic_align_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Position on tile")
            .style(ComboStyle::DropDownList)
            .items(["Top Left", "Bottom Center", "Bottom Left"])
            .with_hint("Where the picture sits relative to the tile")
            .bounds(350, 100, 140, 21)
            .on_change(combo_values(
                doc_key,
                "anchor",
                vec![
                    "top_left".to_owned(),
                    "bottom_center".to_owned(),
                    "bottom_left".to_owned(),
                ],
            )),
    );
    let pic_offx_label = ui.add(scroll, label("Offset X:", false).bounds(236, 132, 58, 14));
    let pic_offx_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Offset X")
            .range(-512, 512)
            .bounds(296, 126, 62, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "offset_x".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_offy_label = ui.add(scroll, label("Offset Y:", false).bounds(368, 132, 58, 14));
    let pic_offy_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Offset Y")
            .range(-512, 512)
            .bounds(428, 126, 62, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "offset_y".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_opacity_label = ui.add(
        scroll,
        label("Opacity (%):", false).bounds(500, 132, 58, 14),
    );
    let pic_opacity_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Opacity percent")
            .range(1, 100)
            .with_hint("100% is solid; 1% is almost transparent")
            .bounds(560, 126, 50, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "opacity".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_anim_label = ui.add(scroll, label("Animation:", false).bounds(236, 158, 76, 14));
    let pic_anim_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Animation")
            .style(ComboStyle::DropDownList)
            .items(["None", "Tile", "Wall"])
            .bounds(314, 152, 86, 21)
            .on_change(combo_values(
                doc_key,
                "animation",
                vec!["none".to_owned(), "tile".to_owned(), "wall".to_owned()],
            )),
    );
    let pic_sample_view = ui.add(
        scroll,
        ImageView::empty()
            .center(true)
            .with_accessible_name("Layer sample")
            .with_hint("Live sample of this layer on map tiles")
            .bounds(236, 182, 210, 110),
    );
    let pic_sample_label = ui.add(
        scroll,
        label("Live sample", false)
            .text_color(ColorRole::GrayText)
            .bounds(452, 182, 240, 30),
    );
    let pic_adv_group = ui.add(scroll, GroupBox::new("Advanced").bounds(236, 302, 460, 250));
    let pic_key_label = ui.add(scroll, label("Key:", false).bounds(248, 324, 110, 14));
    let pic_key_edit = ui.add(
        scroll,
        Edit::new("")
            .with_accessible_name("Picture layer key")
            .with_hint("Name used in map files and the schema")
            .bounds(360, 318, 160, 21)
            .on_change(setting_msg(doc_key, "key")),
    );
    let pic_order_label = ui.add(
        scroll,
        label("Order in pass:", false)
            .with_hint("Draw order inside the same drawn pass; lower values draw first")
            .bounds(532, 324, 100, 14),
    );
    let pic_order_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Order in pass")
            .with_hint("Draw order inside the same drawn pass; lower values draw first")
            .range(-100000, 100000)
            .bounds(636, 318, 54, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "order".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_resoff_label = ui.add(
        scroll,
        label("Graphic offset:", false)
            .with_hint("Offset added to the stored tile number to find its graphic")
            .bounds(248, 350, 100, 14),
    );
    let pic_resoff_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Graphic offset")
            .with_hint("Offset added to the stored tile number to find its graphic")
            .range(-32768, 32768)
            .bounds(360, 344, 70, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "resource_offset".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_celloff_label = ui.add(
        scroll,
        label("Row offset:", false)
            .with_hint("Row difference between the map cell and the stored tile row")
            .bounds(450, 350, 78, 14),
    );
    let pic_celloff_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Row offset")
            .with_hint("Row difference between the map cell and the stored tile row")
            .range(-8, 8)
            .bounds(534, 344, 56, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "cell_offset_y".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_thresh_label = ui.add(
        scroll,
        label("Frame width:", false)
            .with_hint("Bitmaps wider than this split into the frames below")
            .bounds(248, 376, 100, 14),
    );
    let pic_thresh_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Frame width threshold")
            .with_hint("Bitmaps wider than this split into the frames below")
            .range(0, 4096)
            .bounds(360, 370, 70, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "threshold".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_frames_label = ui.add(
        scroll,
        label("Frames:", false)
            .with_hint("Number of animation frames across the bitmap width")
            .bounds(450, 376, 60, 14),
    );
    let pic_frames_spin = ui.add(
        scroll,
        SpinEdit::new()
            .with_accessible_name("Frames")
            .with_hint("Number of animation frames across the bitmap width")
            .range(0, 64)
            .bounds(534, 370, 56, 21)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "frames".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_fill_label = ui.add(
        scroll,
        label("Fill field:", false)
            .with_hint("Map header field supplying the tile for empty cells")
            .bounds(248, 402, 100, 14),
    );
    let fill_value = schema
        .and_then(map_layout_format)
        .unwrap_or_else(|| "emf".into());
    let fill_store_values = vec![fill_value.clone(), String::new()];
    let mut fill_options: Vec<(String, String)> = vec![(String::new(), "(None)".to_owned())];
    if let Some(schema) = schema {
        for field in &schema.fields {
            if matches!(field.ty, FieldType::Int { .. }) {
                fill_options.push((field.name.clone(), crate::display::field_label(field)));
            }
        }
    }
    let fill_labels: Vec<String> = fill_options
        .iter()
        .map(|(_, label)| label.clone())
        .collect();
    let fill_values: Vec<String> = fill_options
        .iter()
        .map(|(value, _)| value.clone())
        .collect();
    let pic_fill_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Fill field")
            .with_hint("Map header field supplying the tile for empty cells")
            .style(ComboStyle::DropDownList)
            .items(fill_labels)
            .bounds(360, 396, 170, 21)
            .on_change(combo_values(doc_key, "fill_field", fill_values)),
    );
    let pic_icon_label = ui.add(
        scroll,
        label("Palette icon:", false)
            .with_hint("Graphic shown for this layer in the map palette")
            .bounds(248, 428, 100, 14),
    );
    let pic_icon_btn = ui.add(
        scroll,
        Button::new("Choose\u{2026}")
            .with_accessible_name("Palette icon")
            .with_hint("Choose the graphic shown in the palette")
            .bounds(360, 422, 128, 21)
            .on_click(Msg::Schema(SchemaMsg::LayerIconPick {
                doc: doc_key.clone(),
            })),
    );
    let pic_icon_clear_btn = ui.add(
        scroll,
        Button::new("Clear")
            .with_accessible_name("Clear palette icon")
            .with_hint("Remove the palette icon")
            .bounds(492, 422, 54, 21)
            .on_click(Msg::Schema(SchemaMsg::LayerSetting {
                doc: doc_key.clone(),
                key: "icon".into(),
                value: String::new(),
            })),
    );
    let pic_spechidden_check = ui.add(
        scroll,
        CheckBox::new("Hide on trap tiles")
            .bounds(248, 452, 160, 18)
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "spec_hidden".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let pic_store_label = ui.add(
        scroll,
        label("Store in file:", false).bounds(248, 478, 100, 14),
    );
    let pic_store_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Store picture layer in file")
            .style(ComboStyle::DropDownList)
            .items(["Map (EMF)", "Not exported"])
            .bounds(360, 472, 170, 21)
            .on_change(combo_values(doc_key, "storage", fill_store_values.clone())),
    );

    // ---------------- Objects layer controls ----------------
    let obj_title = ui.add(scroll, label("Objects Layer", true).bounds(236, 4, 240, 16));
    let obj_name_label = ui.add(scroll, label("Name:", false).bounds(236, 28, 100, 14));
    let obj_name_edit = ui.add(
        scroll,
        Edit::new("")
            .with_accessible_name("Objects layer name")
            .bounds(342, 22, 218, 21)
            .on_change(setting_msg(doc_key, "name")),
    );
    let obj_stack_check = ui.add(
        scroll,
        CheckBox::new("Several on one tile")
            .bounds(236, 52, 160, 18)
            .with_hint("Allow a stack of these objects on the same tile")
            .on_change({
                let doc = doc_key.clone();
                move |value| {
                    Msg::Schema(SchemaMsg::LayerSetting {
                        doc: doc.clone(),
                        key: "stack".into(),
                        value: value.to_string(),
                    })
                }
            }),
    );
    let obj_requires_label = ui.add(
        scroll,
        label("Needs a tile type:", false).bounds(236, 78, 104, 14),
    );
    let mut requires_options: Vec<(String, String)> = vec![(String::new(), "(None)".to_owned())];
    if let Some(schema) = schema
        && let Some(map) = schema.map.as_ref()
    {
        for grid in &map.grid_layers {
            if let Some(definition) = schema.enum_def(&grid.enum_name) {
                for flag in definition.flags.keys() {
                    requires_options.push((
                        format!("{}:{}", grid.key, flag),
                        format!(
                            "{} ({})",
                            grid.label,
                            crate::display::title_case_label(&flag.replace('_', " "))
                        ),
                    ));
                }
            }
        }
    }
    let requires_labels: Vec<String> = requires_options
        .iter()
        .map(|(_, label)| label.clone())
        .collect();
    let requires_values: Vec<String> = requires_options
        .iter()
        .map(|(value, _)| value.clone())
        .collect();
    let obj_requires_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Needs a tile type")
            .style(ComboStyle::DropDownList)
            .items(requires_labels)
            .bounds(346, 72, 214, 21)
            .on_change(combo_values(doc_key, "requires", requires_values)),
    );
    let obj_marker_color_label = ui.add(
        scroll,
        label("Marker color:", false).bounds(236, 104, 100, 14),
    );
    let obj_marker_color_btn = ui.add(
        scroll,
        Button::new("")
            .with_accessible_name("Marker color")
            .with_hint("Choose the map marker color")
            .image(swatch_for_hex("#e0a030", button_text))
            .bounds(342, 98, 54, 21)
            .on_click(Msg::Schema(SchemaMsg::LayerColorPick {
                doc: doc_key.clone(),
                target: "marker".into(),
            })),
    );
    let obj_marker_glyph_label = ui.add(scroll, label("Symbol:", false).bounds(442, 104, 56, 14));
    let obj_marker_glyph_btn = ui.add(
        scroll,
        Button::new("")
            .with_accessible_name("Marker symbol")
            .with_hint("Choose the map marker symbol")
            .image(swatch_for_hex("#e0a030", button_text))
            .bounds(500, 98, 68, 21)
            .on_click(Msg::Schema(SchemaMsg::LayerSymbolPick {
                doc: doc_key.clone(),
                target: "object_marker".into(),
            })),
    );
    let obj_fields_grid = ui.add(
        scroll,
        Grid::new()
            .with_accessible_name("Object layer fields")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(236, 128, 520, 180)
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::LayerFieldSelect {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::LayerFieldCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );
    ui[obj_fields_grid].set_columns(field_row_columns(project, schema));
    let obj_addfield_btn = ui.add(
        scroll,
        Button::new("Add Field...")
            .bounds(236, 312, 94, 22)
            .on_click(action_msg(doc_key, SchemaLayerAction::AddField)),
    );
    let obj_removefield_btn = ui.add(
        scroll,
        Button::new("Remove Field")
            .bounds(334, 312, 100, 22)
            .on_click(action_msg(doc_key, SchemaLayerAction::RemoveField)),
    );
    let obj_detail_label = ui.add(scroll, label("Help:", false).bounds(236, 340, 50, 14));
    let obj_detail_help = ui.add(
        scroll,
        Memo::new("")
            .with_accessible_name("Object field help")
            .word_wrap(true)
            .with_scroll_bars(ScrollBars::Vertical)
            .with_hint("Help text shown for this field in the map editor")
            .bounds(290, 334, 466, 46)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::LayerFieldDetail {
                        doc: doc.clone(),
                        key: SchemaDetailKey::Help,
                        text,
                    })
                }
            }),
    );
    let obj_adv_group = ui.add(scroll, GroupBox::new("Advanced").bounds(236, 388, 460, 96));
    let obj_key_label = ui.add(scroll, label("Key:", false).bounds(248, 410, 86, 14));
    let obj_key_edit = ui.add(
        scroll,
        Edit::new("")
            .with_accessible_name("Objects layer key")
            .with_hint("Name used in map files and the schema")
            .bounds(336, 404, 200, 21)
            .on_change(setting_msg(doc_key, "key")),
    );
    let obj_store_label = ui.add(
        scroll,
        label("Store in file:", false).bounds(248, 442, 104, 14),
    );
    let obj_store_combo = ui.add(
        scroll,
        ComboBox::new()
            .with_accessible_name("Store objects layer in file")
            .style(ComboStyle::DropDownList)
            .items(["Map (EMF)", "Not exported"])
            .bounds(354, 436, 180, 21)
            .on_change(combo_values(doc_key, "storage", fill_store_values.clone())),
    );

    // ---------------- Tile types controls ----------------
    let tile_title = ui.add(scroll, label("Tile Types", true).bounds(236, 4, 240, 16));
    let tile_hint = ui.add(
        scroll,
        label(
            "Tile types are the same list as on the Enums page. Add one here or edit its settings.",
            false,
        )
        .word_wrap(true)
        .text_color(ColorRole::GrayText)
        .bounds(236, 26, 520, 30),
    );
    let tile_grid = ui.add(
        scroll,
        Grid::new()
            .with_accessible_name("Tile types")
            .row_select(true)
            .hide_selection(false)
            .indicator(false)
            .with_row_height(34)
            .bounds(236, 60, 520, 240)
            .column(GridColumn::new("Name").with_width(180))
            .column(GridColumn::new("Number").with_width(70))
            .column(GridColumn::new("Color").with_width(100).read_only())
            .column(GridColumn::new("Symbol").with_width(96).read_only())
            .on_select({
                let doc = doc_key.clone();
                move |row, col| {
                    Msg::Schema(SchemaMsg::LayerTileSelect {
                        doc: doc.clone(),
                        row,
                        col,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::LayerTileCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );
    LayersState {
        list,
        add_picture_btn,
        add_objects_btn,
        add_tile_btn,
        remove_btn,
        up_btn,
        down_btn,
        pic_title,
        pic_name_label,
        pic_name_edit,
        pic_gfx_label,
        pic_gfx_combo,
        pic_gfx_options: gfx_options,
        pic_pass_label,
        pic_pass_combo,
        pic_align_label,
        pic_align_combo,
        pic_offx_label,
        pic_offx_spin,
        pic_offy_label,
        pic_offy_spin,
        pic_opacity_label,
        pic_opacity_spin,
        pic_anim_label,
        pic_anim_combo,
        pic_sample_view,
        pic_sample_label,
        pic_adv_group,
        pic_key_label,
        pic_key_edit,
        pic_order_label,
        pic_order_spin,
        pic_resoff_label,
        pic_resoff_spin,
        pic_celloff_label,
        pic_celloff_spin,
        pic_thresh_label,
        pic_thresh_spin,
        pic_frames_label,
        pic_frames_spin,
        pic_fill_label,
        pic_fill_combo,
        pic_fill_options: fill_options,
        pic_icon_label,
        pic_icon_btn,
        pic_icon_clear_btn,
        pic_spechidden_check,
        pic_store_label,
        pic_store_combo,
        obj_title,
        obj_name_label,
        obj_name_edit,
        obj_stack_check,
        obj_requires_label,
        obj_requires_combo,
        obj_requires_options: requires_options,
        obj_marker_color_label,
        obj_marker_color_btn,
        obj_marker_glyph_label,
        obj_marker_glyph_btn,
        obj_fields_grid,
        obj_addfield_btn,
        obj_removefield_btn,
        obj_detail_label,
        obj_detail_help,
        obj_adv_group,
        obj_key_label,
        obj_key_edit,
        obj_store_label,
        obj_store_combo,
        tile_title,
        tile_hint,
        tile_grid,
        selected_tile: None,
        rows: Vec::new(),
        selected: None,
        selected_field: None,
        last_added_field: None,
        field_rows: Vec::new(),
        dialog: None,
        symbol_dialog: None,
        bitmaps: bitmaps.cloned(),
    }
}

fn field_row_columns(project: &Project, schema: Option<&Schema>) -> Vec<GridColumn> {
    let type_labels: Vec<String> = schema
        .map(field_type_options)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    let group_labels: Vec<String> = schema
        .map(field_group_options)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    let ref_labels: Vec<String> = field_table_options(project)
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    let store_labels: Vec<String> = schema
        .map(|schema| field_store_options(project, schema))
        .unwrap_or_default()
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    vec![
        GridColumn::new("Name").with_width(96),
        GridColumn::new("Type").with_width(96).combo(type_labels),
        GridColumn::new("Min/Max").with_width(68),
        GridColumn::new("Default").with_width(52),
        GridColumn::new("Label").with_width(92),
        GridColumn::new("Group").with_width(80).combo(group_labels),
        GridColumn::new("Roles").with_width(90),
        GridColumn::new("Ref").with_width(80).combo(ref_labels),
        GridColumn::new("Tooltip").with_width(42).check(),
        GridColumn::new("Widget").with_width(56),
        GridColumn::new("Reserved").with_width(56).check(),
        GridColumn::new("Store in File")
            .with_width(96)
            .combo(store_labels),
    ]
}

// ---------------------------------------------------------------------------
// Refresh
// ---------------------------------------------------------------------------

pub(crate) fn refresh(
    ui: &mut Ui<Msg>,
    state: &mut LayersState,
    schema: &Schema,
    project: &Project,
) {
    let Some(map) = schema.map.as_ref() else {
        return;
    };
    let pass_rank = |pass: DrawPass| match pass {
        DrawPass::Ground => 0,
        DrawPass::Shadow => 1,
        DrawPass::Row => 2,
        DrawPass::Overlay2 => 3,
    };
    let mut picture_order: Vec<usize> = (0..map.graphic_layers.len()).collect();
    picture_order.sort_by_key(|index| {
        let layer = &map.graphic_layers[*index];
        (pass_rank(layer.pass), layer.order, *index)
    });
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    for index in picture_order {
        let layer = &map.graphic_layers[index];
        rows.push(LayerRef {
            kind: LayerKind::Picture,
            key: layer.key.clone(),
        });
        cells.push(vec![
            if layer.label.trim().is_empty() {
                layer.key.clone()
            } else {
                layer.label.clone()
            },
            "Picture".to_owned(),
        ]);
    }
    for layer in &map.grid_layers {
        rows.push(LayerRef {
            kind: LayerKind::TileTypes,
            key: layer.key.clone(),
        });
        cells.push(vec![layer.label.clone(), "Tile Types".to_owned()]);
    }
    for layer in &map.entity_layers {
        rows.push(LayerRef {
            kind: LayerKind::Objects,
            key: layer.key.clone(),
        });
        cells.push(vec![
            crate::display::entity_layer_label(layer),
            "Objects".to_owned(),
        ]);
    }
    // Preserve the selection when that layer still exists.
    if let Some(selected) = &state.selected
        && !rows.iter().any(|row| row == selected)
    {
        state.selected = None;
    }
    if state.selected.is_none() {
        state.selected = rows.first().cloned();
    }
    state.rows = rows;
    ui[state.list].set_cells(cells);
    let selected_row = state
        .selected
        .as_ref()
        .and_then(|selected| state.rows.iter().position(|row| row == selected));
    ui[state.list].set_selected(selected_row.map(|row| (row, 0)));

    let selected = state.selected.clone();
    let selected_kind = selected.as_ref().map(|row| row.kind);
    refresh_layer_buttons(ui, state, selected_kind, !map.grid_layers.is_empty());

    refresh_picture(ui, state, schema, map, project, selected.as_ref());
    refresh_objects(ui, state, schema, project, selected.as_ref());
    show_tiles(ui, state, selected_kind == Some(LayerKind::TileTypes));
    refresh_tiles(ui, state, schema, project);
    if let Some(dialog) = &state.dialog {
        refresh_dialog(ui, dialog, schema, project);
    }
}

fn refresh_layer_buttons(
    ui: &mut Ui<Msg>,
    state: &LayersState,
    selected: Option<LayerKind>,
    has_tile_grid: bool,
) {
    let (can_remove, can_move, remove_hint, up_hint, down_hint) = match selected {
        Some(LayerKind::Picture) => (
            true,
            true,
            "Remove the selected picture layer",
            "Move the selected picture layer up",
            "Move the selected picture layer down",
        ),
        Some(LayerKind::Objects) => (
            true,
            true,
            "Remove the selected objects layer",
            "Move the selected objects layer up",
            "Move the selected objects layer down",
        ),
        Some(LayerKind::TileTypes) => (
            false,
            false,
            "Tile types are removed on the Enums page",
            "Tile type order is fixed by its number",
            "Tile type order is fixed by its number",
        ),
        None => (
            false,
            false,
            "Select a layer first",
            "Select a layer first",
            "Select a layer first",
        ),
    };
    ui[state.remove_btn].set_enabled(can_remove);
    ui[state.up_btn].set_enabled(can_move);
    ui[state.down_btn].set_enabled(can_move);
    ui[state.remove_btn].set_hint(remove_hint);
    ui[state.up_btn].set_hint(up_hint);
    ui[state.down_btn].set_hint(down_hint);
    ui[state.add_tile_btn].set_enabled(has_tile_grid);
    ui[state.add_tile_btn].set_hint(if has_tile_grid {
        "Add a tile type to the tile grid's list"
    } else {
        "Add a tile grid layer before adding tile types"
    });
}

fn show_picture(ui: &mut Ui<Msg>, state: &mut LayersState, visible: bool) {
    // Labels, edits, combos and spins are toggled in one place.
    ui[state.pic_title].set_visible(visible);
    ui[state.pic_name_label].set_visible(visible);
    ui[state.pic_name_edit].set_visible(visible);
    ui[state.pic_gfx_label].set_visible(visible);
    ui[state.pic_gfx_combo].set_visible(visible);
    ui[state.pic_pass_label].set_visible(visible);
    ui[state.pic_pass_combo].set_visible(visible);
    ui[state.pic_align_label].set_visible(visible);
    ui[state.pic_align_combo].set_visible(visible);
    ui[state.pic_offx_label].set_visible(visible);
    ui[state.pic_offx_spin].set_visible(visible);
    ui[state.pic_offy_label].set_visible(visible);
    ui[state.pic_offy_spin].set_visible(visible);
    ui[state.pic_opacity_label].set_visible(visible);
    ui[state.pic_opacity_spin].set_visible(visible);
    ui[state.pic_anim_label].set_visible(visible);
    ui[state.pic_anim_combo].set_visible(visible);
    ui[state.pic_sample_view].set_visible(visible);
    ui[state.pic_sample_label].set_visible(visible);
    ui[state.pic_adv_group].set_visible(visible);
    ui[state.pic_key_label].set_visible(visible);
    ui[state.pic_key_edit].set_visible(visible);
    ui[state.pic_order_label].set_visible(visible);
    ui[state.pic_order_spin].set_visible(visible);
    ui[state.pic_resoff_label].set_visible(visible);
    ui[state.pic_resoff_spin].set_visible(visible);
    ui[state.pic_celloff_label].set_visible(visible);
    ui[state.pic_celloff_spin].set_visible(visible);
    ui[state.pic_thresh_label].set_visible(visible);
    ui[state.pic_thresh_spin].set_visible(visible);
    ui[state.pic_frames_label].set_visible(visible);
    ui[state.pic_frames_spin].set_visible(visible);
    ui[state.pic_fill_label].set_visible(visible);
    ui[state.pic_fill_combo].set_visible(visible);
    ui[state.pic_icon_label].set_visible(visible);
    ui[state.pic_icon_btn].set_visible(visible);
    ui[state.pic_icon_clear_btn].set_visible(visible);
    ui[state.pic_spechidden_check].set_visible(visible);
    ui[state.pic_store_label].set_visible(visible);
    ui[state.pic_store_combo].set_visible(visible);
}

fn show_objects(ui: &mut Ui<Msg>, state: &mut LayersState, visible: bool) {
    ui[state.obj_title].set_visible(visible);
    ui[state.obj_name_label].set_visible(visible);
    ui[state.obj_name_edit].set_visible(visible);
    ui[state.obj_stack_check].set_visible(visible);
    ui[state.obj_requires_label].set_visible(visible);
    ui[state.obj_requires_combo].set_visible(visible);
    ui[state.obj_marker_color_label].set_visible(visible);
    ui[state.obj_marker_color_btn].set_visible(visible);
    ui[state.obj_marker_glyph_label].set_visible(visible);
    ui[state.obj_marker_glyph_btn].set_visible(visible);
    ui[state.obj_fields_grid].set_visible(visible);
    ui[state.obj_addfield_btn].set_visible(visible);
    ui[state.obj_removefield_btn].set_visible(visible);
    ui[state.obj_detail_label].set_visible(visible);
    ui[state.obj_detail_help].set_visible(visible);
    ui[state.obj_adv_group].set_visible(visible);
    ui[state.obj_key_label].set_visible(visible);
    ui[state.obj_key_edit].set_visible(visible);
    ui[state.obj_store_label].set_visible(visible);
    ui[state.obj_store_combo].set_visible(visible);
}

fn show_tiles(ui: &mut Ui<Msg>, state: &mut LayersState, visible: bool) {
    ui[state.tile_title].set_visible(visible);
    ui[state.tile_hint].set_visible(visible);
    ui[state.tile_grid].set_visible(visible);
}

fn refresh_picture(
    ui: &mut Ui<Msg>,
    state: &mut LayersState,
    schema: &Schema,
    map: &eostudio_core::schema::MapSchema,
    project: &Project,
    selected: Option<&LayerRef>,
) {
    let layer = selected
        .filter(|row| row.kind == LayerKind::Picture)
        .and_then(|row| map.graphic_layers.iter().find(|layer| layer.key == row.key));
    show_picture(ui, state, layer.is_some());
    let Some(layer) = layer else {
        return;
    };
    if ui[state.pic_name_edit].text() != layer.label && !ui.has_focus(state.pic_name_edit) {
        ui[state.pic_name_edit].set_text(layer.label.clone());
    }
    let gfx_index = state
        .pic_gfx_options
        .iter()
        .position(|(file, _)| *file == layer.gfx);
    if ui[state.pic_gfx_combo].selected() != gfx_index {
        ui[state.pic_gfx_combo].set_selected(gfx_index);
    }
    let pass_index = match layer.pass {
        DrawPass::Ground => 0,
        DrawPass::Shadow => 1,
        DrawPass::Row => 2,
        DrawPass::Overlay2 => 3,
    };
    if ui[state.pic_pass_combo].selected() != Some(pass_index) {
        ui[state.pic_pass_combo].set_selected(Some(pass_index));
    }
    let anchor_index = match layer.anchor {
        Anchor::TopLeft => 0,
        Anchor::BottomCenter => 1,
        Anchor::BottomLeft => 2,
    };
    if ui[state.pic_align_combo].selected() != Some(anchor_index) {
        ui[state.pic_align_combo].set_selected(Some(anchor_index));
    }
    set_spin(ui, state.pic_offx_spin, layer.offset_x);
    set_spin(ui, state.pic_offy_spin, layer.offset_y);
    set_spin(
        ui,
        state.pic_opacity_spin,
        opacity_percent_from_stored(layer.blend_alpha),
    );
    let anim_index = match layer.animation {
        AnimationRule::None => 0,
        AnimationRule::Tile => 1,
        AnimationRule::Wall => 2,
    };
    if ui[state.pic_anim_combo].selected() != Some(anim_index) {
        ui[state.pic_anim_combo].set_selected(Some(anim_index));
    }
    if ui[state.pic_key_edit].text() != layer.key && !ui.has_focus(state.pic_key_edit) {
        ui[state.pic_key_edit].set_text(layer.key.clone());
    }
    set_spin(ui, state.pic_order_spin, clamp_i32(layer.order));
    set_spin(ui, state.pic_resoff_spin, layer.resource_offset);
    set_spin(ui, state.pic_celloff_spin, layer.cell_offset_y);
    set_spin(
        ui,
        state.pic_thresh_spin,
        i32::try_from(layer.animation_threshold).unwrap_or(i32::MAX),
    );
    set_spin(ui, state.pic_frames_spin, i32::from(layer.animation_frames));
    let fill_name = layer.fill_field.clone().unwrap_or_default();
    let fill_index = state
        .pic_fill_options
        .iter()
        .position(|(value, _)| *value == fill_name);
    if ui[state.pic_fill_combo].selected() != fill_index {
        ui[state.pic_fill_combo].set_selected(fill_index);
    }
    let icon_caption = layer
        .icon
        .as_deref()
        .map(|icon| icon_display_label(project, icon))
        .unwrap_or_else(|| "Choose\u{2026}".to_owned());
    if ui[state.pic_icon_btn].caption() != icon_caption {
        ui[state.pic_icon_btn].set_caption(icon_caption);
    }
    ui[state.pic_icon_clear_btn].set_enabled(layer.icon.is_some());
    if ui[state.pic_spechidden_check].is_checked() != layer.spec_hidden {
        ui[state.pic_spechidden_check].set_checked(layer.spec_hidden);
    }
    let store_index = if layer_is_stored(schema, &layer.key) {
        0
    } else {
        1
    };
    if ui[state.pic_store_combo].selected() != Some(store_index) {
        ui[state.pic_store_combo].set_selected(Some(store_index));
    }
    // Live sample built with the real map renderer.
    let image = build_sample_image(schema, project, layer, state.bitmaps.as_ref());
    ui[state.pic_sample_view].set_image(image);
    ui[state.pic_sample_label].set_caption(format!(
        "{} on {}",
        layer
            .icon
            .as_deref()
            .map(|_| "First graphic")
            .unwrap_or("First graphic"),
        project.gfx_display_name(&layer.gfx)
    ));
}

fn set_spin(ui: &mut Ui<Msg>, handle: Handle<SpinEdit<Msg>>, value: i32) {
    if ui[handle].value() != value && !ui.has_focus(handle) {
        ui[handle].set_value(value);
    }
}

fn clamp_i32(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX })
}

fn build_sample_image(
    schema: &Schema,
    project: &Project,
    layer: &GraphicLayerDef,
    source: Option<&AppBitmapSource>,
) -> Option<Image> {
    let source = source?;
    let mut map = MapDocument::empty(schema);
    let width = eostudio_core::map_model::map_width(&map, schema).clamp(5, 6);
    let height = eostudio_core::map_model::map_height(&map, schema).clamp(3, 4);
    eostudio_core::map_model::set_map_size(&mut map, schema, width, height);
    let graphic = first_graphic(project, layer);
    let mut rows = Vec::new();
    for y in 0..height {
        let mut tiles = Vec::new();
        for x in 0..width {
            if (x + y) % 2 == 0 {
                tiles.push(GraphicTile { x, graphic });
            }
        }
        if !tiles.is_empty() {
            rows.push(GraphicRow { y, tiles });
        }
    }
    map.graphic_layers
        .insert(layer.key.clone(), GraphicLayer { rows });
    let index = schema
        .map
        .as_ref()
        .and_then(|map| {
            map.graphic_layers
                .iter()
                .position(|def| def.key == layer.key)
        })
        .unwrap_or(0);
    let mut layers = vec![
        false;
        schema
            .map
            .as_ref()
            .map_or(0, |map| map.graphic_layers.len())
    ];
    if let Some(slot) = layers.get_mut(index) {
        *slot = true;
    }
    let options = eostudio_render::MapRenderOptions {
        layers,
        animate: false,
        show_editor_overlays: false,
        center: Some(((width / 2).max(0), (height / 2).max(0))),
        ..Default::default()
    };
    let clock = eostudio_render::Clock::from_ticks(0);
    let view_size = (210, 110);
    let (scene, camera) = crate::map_doc::build_scene_for_map(
        &map, project, source, &options, &clock, false, false, false, None, view_size, 100,
    );
    let image = eostudio_render::rasterise(
        &scene,
        source,
        view_size.0 as u32,
        view_size.1 as u32,
        camera,
    );
    Image::from_rgba(image.width as u32, image.height as u32, image.pixels).ok()
}

fn first_graphic(project: &Project, layer: &GraphicLayerDef) -> i32 {
    let mut ids = project.gfx_ids(&layer.gfx);
    ids.sort_unstable();
    for resource in ids {
        let value = i64::from(resource) - i64::from(layer.resource_offset);
        if value > 0 && value <= i64::from(i32::MAX) {
            return value as i32;
        }
    }
    1
}

fn refresh_objects(
    ui: &mut Ui<Msg>,
    state: &mut LayersState,
    schema: &Schema,
    project: &Project,
    selected: Option<&LayerRef>,
) {
    let layer = selected
        .filter(|row| row.kind == LayerKind::Objects)
        .and_then(|row| schema.entity_layer(&row.key));
    show_objects(ui, state, layer.is_some());
    let Some(layer) = layer else {
        return;
    };
    if ui[state.obj_name_edit].text() != layer.label && !ui.has_focus(state.obj_name_edit) {
        ui[state.obj_name_edit].set_text(layer.label.clone());
    }
    if ui[state.obj_stack_check].is_checked() != layer.stack {
        ui[state.obj_stack_check].set_checked(layer.stack);
    }
    let requires_value = layer
        .requires
        .as_ref()
        .map(|requires| format!("{}:{}", requires.grid, requires.flag))
        .unwrap_or_default();
    let requires_index = state
        .obj_requires_options
        .iter()
        .position(|(value, _)| *value == requires_value);
    if ui[state.obj_requires_combo].selected() != requires_index {
        ui[state.obj_requires_combo].set_selected(requires_index);
    }
    let color = layer
        .marker_color
        .clone()
        .unwrap_or_else(|| "#e0a030".to_owned());
    let button_text = ui.scheme().button_text;
    ui[state.obj_marker_color_btn].set_image(Some(swatch_for_hex(&color, button_text)));
    let glyph = entity_marker_symbol(layer);
    ui[state.obj_marker_glyph_btn].set_image(Some(object_marker_image(
        &color,
        &glyph,
        button_text,
    )));
    if ui[state.obj_key_edit].text() != layer.key && !ui.has_focus(state.obj_key_edit) {
        ui[state.obj_key_edit].set_text(layer.key.clone());
    }
    let stored = layer_is_stored(schema, &layer.key);
    let store_index = if stored { 0 } else { 1 };
    if ui[state.obj_store_combo].selected() != Some(store_index) {
        ui[state.obj_store_combo].set_selected(Some(store_index));
    }

    // Fields grid (same columns as the Records Fields page).
    let mut rows = Vec::new();
    flatten_fields(&layer.fields, &[], 0, &mut rows);
    state.field_rows = rows;
    if let Some(selected_field) = &state.selected_field
        && !state
            .field_rows
            .iter()
            .any(|meta| &meta.path == selected_field)
    {
        state.selected_field = None;
    }
    if state.selected_field.is_none() {
        state.selected_field = state
            .last_added_field
            .as_ref()
            .and_then(|name| {
                state
                    .field_rows
                    .iter()
                    .position(|meta| meta.path.to_string() == *name)
            })
            .or_else(|| (!state.field_rows.is_empty()).then_some(0))
            .and_then(|row| state.field_rows.get(row).map(|meta| meta.path.clone()));
    }
    state.last_added_field = None;
    ui[state.obj_fields_grid].set_columns(field_row_columns(project, Some(schema)));
    let layout_cells = field_row_cells(schema, project, layer, state);
    ui[state.obj_fields_grid].set_cells(layout_cells);
    let selected_row = state.selected_field.as_ref().and_then(|selected| {
        state
            .field_rows
            .iter()
            .position(|meta| &meta.path == selected)
    });
    ui[state.obj_fields_grid].set_selected(selected_row.map(|row| (row, 0)));
    refresh_object_field_detail(ui, state, layer);
}

fn field_row_cells(
    schema: &Schema,
    project: &Project,
    layer: &EntityLayerDef,
    state: &LayersState,
) -> Vec<Vec<String>> {
    state
        .field_rows
        .iter()
        .map(|meta| {
            let Some(field) = super::locate_field(&layer.fields, meta.path.segments()) else {
                return vec![String::new(); FIELD_COL_COUNT];
            };
            let indent = if meta.depth == 0 {
                String::new()
            } else {
                format!("{} ", "·".repeat(meta.depth))
            };
            let stored = if entity_field_is_stored(schema, &layer.key, &field.name) {
                stored_layout_label(schema)
            } else {
                "Not exported".to_owned()
            };
            vec![
                format!("{indent}{}", field.name),
                field_type_display(schema, &field.ty),
                format_field_bounds(field),
                format_default(field.default.as_ref()),
                field.hints.label.clone().unwrap_or_default(),
                field.hints.group.clone().unwrap_or_default(),
                format_roles(&field.roles),
                field_ref_display(project, field.reference.as_ref()),
                field.hints.tooltip.to_string(),
                field.hints.widget.clone().unwrap_or_default(),
                field.reserved.to_string(),
                stored,
            ]
        })
        .collect()
}

fn stored_layout_label(schema: &Schema) -> String {
    map_layout_format(schema)
        .map(|format| super::stored_layout_label(&format))
        .unwrap_or_else(|| "Map (EMF)".to_owned())
}

fn refresh_object_field_detail(ui: &mut Ui<Msg>, state: &LayersState, layer: &EntityLayerDef) {
    let field = state
        .selected_field
        .as_ref()
        .and_then(|path| super::locate_field(&layer.fields, path.segments()));
    let help = field
        .and_then(|field| field.hints.help.clone())
        .unwrap_or_default();
    if ui[state.obj_detail_help].text() != help && !ui.has_focus(state.obj_detail_help) {
        ui[state.obj_detail_help].set_text(help);
    }
}

fn refresh_tiles(ui: &mut Ui<Msg>, state: &mut LayersState, schema: &Schema, _project: &Project) {
    let Some(grid) = schema.map.as_ref().and_then(|map| {
        map.grid_layers
            .iter()
            .find(|layer| layer.role.as_deref() == Some("spec"))
            .or_else(|| map.grid_layers.first())
    }) else {
        return;
    };
    let Some(definition) = schema.enum_def(&grid.enum_name) else {
        return;
    };
    let mut cells = Vec::new();
    let mut colors = Vec::new();
    let mut symbols = Vec::new();
    for (label, value) in &definition.values {
        let display = definition
            .attrs
            .get(label)
            .and_then(|attrs| attrs.get("label"))
            .and_then(|value| match value {
                eostudio_core::schema::EnumAttrValue::String(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| crate::display::enum_label(schema, &grid.enum_name, label));
        let color = definition
            .attrs
            .get(label)
            .and_then(|attrs| attrs.get("color"))
            .and_then(|value| match value {
                eostudio_core::schema::EnumAttrValue::String(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "#8a8f98".to_owned());
        colors.push(color);
        symbols.push(tile_symbol_bitmap_image(schema, *value));
        cells.push(vec![
            display,
            value.to_string(),
            String::new(),
            String::new(),
        ]);
    }
    ui[state.tile_grid].set_cells(cells);
    let window_text = ui.scheme().window_text;
    for (row, color) in colors.iter().enumerate() {
        ui[state.tile_grid].set_cell_image(row, 2, Some(swatch_for_hex(color, window_text)));
        ui[state.tile_grid].set_cell_hint(
            row,
            2,
            Some("Click to choose the tile color".to_owned()),
        );
        ui[state.tile_grid].set_cell_image(row, 3, symbols.get(row).cloned().flatten());
        ui[state.tile_grid].set_cell_hint(
            row,
            3,
            Some("Click to choose the tile symbol".to_owned()),
        );
    }
    if let Some(row) = state.selected_tile
        && row >= colors.len()
    {
        state.selected_tile = None;
    }
    if state.selected_tile.is_none() && !colors.is_empty() {
        state.selected_tile = Some(0);
    }
    ui[state.tile_grid].set_selected(state.selected_tile.map(|row| (row, 0)));
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

pub(crate) fn layout(ui: &mut Ui<Msg>, state: &LayersState, content_w: i32, h: i32) {
    macro_rules! set {
        ($handle:expr, $x:expr, $y:expr, $w:expr, $h:expr) => {
            ui[$handle].set_bounds($x, $y, ($w).max(1), ($h).max(1));
        };
    }
    // Reserve the vertical scroll bar so the page never grows a horizontal one.
    let avail_w = (content_w - 16).max(260);
    let left_w = if avail_w >= 600 { 230 } else { 180 };
    let list_h = (h - 90).clamp(120, 360);
    set!(state.list, 8, 84, left_w, list_h);
    let inner_w = (left_w - 16).max(120);
    let add_picture_w = (ui.text_size("Add Picture Layer", false).width + 16)
        .max(112)
        .min(inner_w);
    let add_objects_w = (ui.text_size("Add Objects", false).width + 16)
        .max(72)
        .min((inner_w - add_picture_w - 4).max(48));
    set!(state.add_picture_btn, 8, 4, add_picture_w, 22);
    set!(
        state.add_objects_btn,
        12 + add_picture_w,
        4,
        add_objects_w,
        22
    );
    let add_tile_w = (ui.text_size("Add Tile Type", false).width + 16)
        .max(88)
        .min(inner_w);
    let remove_w = (ui.text_size("Remove", false).width + 16)
        .max(56)
        .min((inner_w - add_tile_w - 4).max(44));
    set!(state.add_tile_btn, 8, 30, add_tile_w, 22);
    set!(state.remove_btn, 12 + add_tile_w, 30, remove_w, 22);
    let up_w = (ui.text_size("Up", false).width + 18).max(44);
    let down_w = (ui.text_size("Down", false).width + 18).max(56);
    set!(state.up_btn, 8, 56, up_w, 22);
    set!(state.down_btn, 12 + up_w, 56, down_w, 22);
    super::ui::fit_schema_grid_columns(ui, state.list, left_w, list_h, 0);

    let rx = left_w + 16;
    let rw = (avail_w - rx - 8).max(220);
    let label_w = (rw / 3).clamp(96, 124);
    let edit_x = rx + label_w + 8;
    let edit_w = (rw - label_w - 8).max(90);

    // Picture layer: main settings + live sample.
    set!(state.pic_title, rx, 4, rw, 16);
    set!(state.pic_name_label, rx, 28, label_w, 14);
    set!(state.pic_name_edit, edit_x, 22, edit_w, 21);
    set!(state.pic_gfx_label, rx, 54, label_w, 14);
    set!(state.pic_gfx_combo, edit_x, 48, edit_w, 21);
    set!(state.pic_pass_label, rx, 80, label_w, 14);
    set!(state.pic_pass_combo, edit_x, 74, edit_w, 21);
    set!(state.pic_align_label, rx, 106, label_w, 14);
    set!(state.pic_align_combo, edit_x, 100, edit_w.min(190), 21);
    let gap = 4;
    let spin_w = (rw / 7).clamp(46, 56);
    let small_label = ((rw - 3 * spin_w - 5 * gap) / 3).clamp(36, 70);
    let mut x = rx;
    set!(state.pic_offx_label, x, 132, small_label, 14);
    x += small_label + gap;
    set!(state.pic_offx_spin, x, 126, spin_w, 21);
    x += spin_w + gap;
    set!(state.pic_offy_label, x, 132, small_label, 14);
    x += small_label + gap;
    set!(state.pic_offy_spin, x, 126, spin_w, 21);
    x += spin_w + gap;
    set!(state.pic_opacity_label, x, 132, small_label, 14);
    x += small_label + gap;
    set!(
        state.pic_opacity_spin,
        x,
        126,
        spin_w.min(rw - (x - rx)),
        21
    );
    set!(state.pic_anim_label, rx, 158, 68, 14);
    set!(
        state.pic_anim_combo,
        rx + 72,
        152,
        (edit_w - 4).min(120),
        21
    );
    let max_sample_h = (h - 340).clamp(64, 110);
    let max_sample_w = (rw - 230).clamp(130, 210);
    let sample_w = max_sample_w.min(max_sample_h * 210 / 110).max(130);
    let sample_h = (sample_w * 110 / 210).min(max_sample_h).max(64);
    set!(state.pic_sample_view, rx, 176, sample_w, sample_h);
    set!(
        state.pic_sample_label,
        rx + sample_w + 8,
        178,
        (rw - sample_w - 8).max(100),
        40
    );
    // Advanced picture group: two equal columns that shrink with the pane.
    let adv_y = 176 + sample_h + 4;
    let adv_h = 160;
    set!(state.pic_adv_group, rx, adv_y, rw, adv_h);
    let ax = rx + 12;
    let inner_w = (rw - 24).max(160);
    let col_gap = 8;
    let col_w = ((inner_w - col_gap) / 2).max(72);
    let ax2 = ax + col_w + col_gap;
    let field_label = 88.min((col_w / 2).max(60));
    let field_gap = 4;
    let ctrl_x = ax + field_label + field_gap;
    let ctrl_w = (col_w - field_label - field_gap).max(44);
    let ctrl_x2 = ax2 + field_label + field_gap;
    let ctrl_w2 = (col_w - field_label - field_gap).max(44);
    set!(state.pic_key_label, ax, adv_y + 20, field_label, 14);
    set!(state.pic_key_edit, ctrl_x, adv_y + 14, ctrl_w, 21);
    set!(state.pic_order_label, ax2, adv_y + 20, field_label, 14);
    set!(state.pic_order_spin, ctrl_x2, adv_y + 14, ctrl_w2, 21);
    set!(state.pic_resoff_label, ax, adv_y + 44, field_label, 14);
    set!(state.pic_resoff_spin, ctrl_x, adv_y + 38, ctrl_w, 21);
    set!(state.pic_celloff_label, ax2, adv_y + 44, field_label, 14);
    set!(state.pic_celloff_spin, ctrl_x2, adv_y + 38, ctrl_w2, 21);
    set!(state.pic_thresh_label, ax, adv_y + 68, field_label, 14);
    set!(state.pic_thresh_spin, ctrl_x, adv_y + 62, ctrl_w, 21);
    set!(state.pic_frames_label, ax2, adv_y + 68, field_label, 14);
    set!(state.pic_frames_spin, ctrl_x2, adv_y + 62, ctrl_w2, 21);
    set!(state.pic_fill_label, ax, adv_y + 92, field_label, 14);
    set!(
        state.pic_fill_combo,
        ctrl_x,
        adv_y + 86,
        (inner_w - field_label - field_gap).max(80),
        21
    );
    set!(state.pic_icon_label, ax, adv_y + 116, field_label, 14);
    let icon_btn_w = (inner_w - field_label - field_gap - 58 - 4).max(70);
    set!(state.pic_icon_btn, ctrl_x, adv_y + 110, icon_btn_w, 21);
    set!(
        state.pic_icon_clear_btn,
        ctrl_x + icon_btn_w + 4,
        adv_y + 110,
        58.min(inner_w - field_label - field_gap - icon_btn_w - 4),
        21
    );
    set!(state.pic_store_label, ax, adv_y + 140, field_label, 14);
    set!(
        state.pic_store_combo,
        ctrl_x,
        adv_y + 134,
        (col_w - field_label - field_gap).max(60),
        21
    );
    set!(
        state.pic_spechidden_check,
        ax2,
        adv_y + 135,
        col_w.max(120),
        18
    );

    // Objects layer.
    set!(state.obj_title, rx, 4, rw, 16);
    set!(state.obj_name_label, rx, 28, label_w, 14);
    set!(state.obj_name_edit, edit_x, 22, edit_w, 21);
    set!(state.obj_stack_check, edit_x, 50, 180.min(edit_w), 18);
    set!(state.obj_requires_label, rx, 80, label_w, 14);
    set!(state.obj_requires_combo, edit_x, 74, edit_w, 21);
    let marker_label_w = (label_w - 16).max(72);
    let marker_btn_x = rx + marker_label_w + 8;
    let symbol_label_x = marker_btn_x + 54 + 10;
    let symbol_btn_x = symbol_label_x + 56;
    set!(state.obj_marker_color_label, rx, 108, marker_label_w, 14);
    set!(state.obj_marker_color_btn, marker_btn_x, 102, 54, 21);
    set!(state.obj_marker_glyph_label, symbol_label_x, 108, 56, 14);
    set!(
        state.obj_marker_glyph_btn,
        symbol_btn_x,
        102,
        (rx + rw - symbol_btn_x).clamp(50, 76),
        21
    );
    let fields_y = 132;
    let fields_h = (h - 286).clamp(96, 220);
    set!(state.obj_fields_grid, rx, fields_y, rw, fields_h);
    super::ui::fit_schema_grid_columns(ui, state.obj_fields_grid, rw, fields_h, FIELD_COL_LABEL);
    set!(state.obj_addfield_btn, rx, fields_y + fields_h + 4, 94, 22);
    set!(
        state.obj_removefield_btn,
        rx + 98,
        fields_y + fields_h + 4,
        100,
        22
    );
    let detail_y = fields_y + fields_h + 32;
    set!(state.obj_detail_label, rx, detail_y + 4, 50, 14);
    set!(
        state.obj_detail_help,
        rx + 54,
        detail_y,
        (rw - 54).max(120),
        40
    );
    let obj_adv_y = detail_y + 46;
    set!(state.obj_adv_group, rx, obj_adv_y, rw, 76);
    set!(state.obj_key_label, rx + 12, obj_adv_y + 18, 70, 14);
    set!(
        state.obj_key_edit,
        rx + 86,
        obj_adv_y + 12,
        (rw - 104).max(90),
        21
    );
    set!(state.obj_store_label, rx + 12, obj_adv_y + 46, 88, 14);
    set!(
        state.obj_store_combo,
        rx + 102,
        obj_adv_y + 40,
        (rw - 120).max(100),
        21
    );

    // Tile types.
    set!(state.tile_title, rx, 4, rw, 16);
    set!(state.tile_hint, rx, 24, rw, 28);
    let tile_grid_h = (h - 64).clamp(110, 320);
    set!(state.tile_grid, rx, 54, rw, tile_grid_h);
    super::ui::fit_schema_grid_columns(ui, state.tile_grid, rw, tile_grid_h, 0);
}

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, message: LayerMsg) {
    match message {
        LayerMsg::Select(row) => {
            let selected = schema_doc_mut(app, doc_key)
                .and_then(|state| state.layers.as_ref())
                .and_then(|layers| layers.rows.get(row).cloned());
            if let Some(state) = schema_doc_mut(app, doc_key)
                && let Some(layers) = state.layers.as_mut()
            {
                layers.selected = selected;
                layers.selected_field = None;
            }
            super::refresh_schema_doc(app, ui, doc_key);
            focus_layer_list(app, ui, doc_key);
        }
        LayerMsg::Setting { key, value } => {
            setting_changed(app, ui, doc_key, &key, &value);
        }
        LayerMsg::Action(action) => {
            handle_action(app, ui, doc_key, action);
        }
        LayerMsg::FieldSelect(row) => {
            let path = schema_doc_mut(app, doc_key)
                .and_then(|state| state.layers.as_ref())
                .and_then(|layers| layers.field_rows.get(row).map(|meta| meta.path.clone()));
            if let Some(state) = schema_doc_mut(app, doc_key)
                && let Some(layers) = state.layers.as_mut()
            {
                layers.selected_field = path;
            }
            super::refresh_schema_doc(app, ui, doc_key);
        }
        LayerMsg::FieldCell { row, col, text } => {
            layer_field_cell(app, ui, doc_key, row, col, &text);
        }
        LayerMsg::FieldDetail { key, text } => {
            layer_field_detail(app, ui, doc_key, key, &text);
        }
        LayerMsg::DialogOption { key, value } => {
            dialog_option(app, ui, doc_key, &key, &value);
        }
        LayerMsg::DialogResult(result) => {
            dialog_result(app, ui, doc_key, result);
        }
        LayerMsg::TileCell { row, col, text } => {
            tile_cell(app, ui, doc_key, row, col, &text);
        }
        LayerMsg::TileSelect { row, col } => {
            if let Some(state) = schema_doc_mut(app, doc_key)
                && let Some(layers) = state.layers.as_mut()
            {
                layers.selected_tile = Some(row);
            }
            super::refresh_schema_doc(app, ui, doc_key);
            if col == 2 {
                open_color_picker(app, ui, doc_key, &format!("tile:{row}"));
            } else if col == 3 {
                open_symbol_picker(app, ui, doc_key, &format!("tile:{row}"));
            }
        }
        LayerMsg::SymbolSelect { row } => {
            if let Some(dialog) = schema_doc_mut(app, doc_key)
                .and_then(|state| state.layers.as_mut())
                .and_then(|layers| layers.symbol_dialog.as_mut())
            {
                dialog.selected = row;
                refresh_symbol_dialog(ui, dialog);
            }
        }
        LayerMsg::SymbolLetter { text } => {
            let border = ui.scheme().window_text;
            let update = schemadoc_symbol_letter(app, doc_key, &text, border);
            if let Some((list, index, image)) = update {
                ui[list].set_image(index, image);
            }
        }
        LayerMsg::SymbolResult(result) => {
            symbol_result(app, ui, doc_key, result);
        }
    }
}

fn schemadoc_symbol_letter(
    app: &mut App,
    doc_key: &DocKey,
    text: &str,
    border: Color,
) -> Option<(Handle<ListView<Msg>>, usize, Image)> {
    let dialog = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_mut())
        .and_then(|layers| layers.symbol_dialog.as_mut())?;
    dialog.letter = text.to_owned();
    let image = if dialog.object_mode {
        object_marker_image(&dialog.color, text, border)
    } else {
        tile_symbol_image(&dialog.color, text)
    };
    Some((
        dialog.list,
        eostudio_render::map::BUILTIN_SYMBOLS.len(),
        image,
    ))
}

fn refresh_symbol_dialog(ui: &mut Ui<Msg>, dialog: &SymbolDialog) {
    let letter_index = eostudio_render::map::BUILTIN_SYMBOLS.len();
    ui[dialog.list].set_selected(dialog.selected);
    ui[dialog.letter_edit].set_enabled(dialog.selected == Some(letter_index));
    if ui[dialog.letter_edit].text() != dialog.letter && !ui.has_focus(dialog.letter_edit) {
        ui[dialog.letter_edit].set_text(dialog.letter.clone());
    }
    ui[dialog.error].set_caption("");
}

/// Opens the symbol picker for an object marker, tile type or the Add Tile Type dialog.
pub(crate) fn open_symbol_picker(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, target: &str) {
    if schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_ref())
        .and_then(|layers| layers.symbol_dialog.as_ref())
        .is_some_and(|dialog| ui.form_rect(dialog.form).is_some())
    {
        return;
    }
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    let (object_mode, color, current) = if target == "object_marker" {
        let Some((LayerKind::Objects, key)) =
            schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
        else {
            return;
        };
        let Some(layer) = schema.entity_layer(&key) else {
            return;
        };
        (
            true,
            layer
                .marker_color
                .clone()
                .unwrap_or_else(|| "#e0a030".to_owned()),
            entity_marker_symbol(layer),
        )
    } else if target == "dialog" {
        let Some((color, symbol)) = schema_doc_mut(app, doc_key)
            .and_then(|state| state.layers.as_ref())
            .and_then(|layers| layers.dialog.as_ref())
            .map(|dialog| (dialog.color.clone(), dialog.symbol.clone()))
        else {
            return;
        };
        (false, color, symbol)
    } else if let Some(row) = target
        .strip_prefix("tile:")
        .and_then(|row| row.parse::<usize>().ok())
    {
        let Some(grid) = schema.map.as_ref().and_then(|map| {
            map.grid_layers
                .iter()
                .find(|layer| layer.role.as_deref() == Some("spec"))
                .or_else(|| map.grid_layers.first())
        }) else {
            return;
        };
        let Some(definition) = schema.enum_def(&grid.enum_name) else {
            return;
        };
        let Some((label, _)) = definition.values.iter().nth(row) else {
            return;
        };
        let color = definition
            .attr(label, "color")
            .and_then(eostudio_core::schema::EnumAttrValue::as_str)
            .unwrap_or("#8a8f98")
            .to_owned();
        let symbol = definition
            .attr(label, "glyph")
            .and_then(eostudio_core::schema::EnumAttrValue::as_str)
            .unwrap_or("•")
            .to_owned();
        (false, color, symbol)
    } else {
        return;
    };
    let builtin_count = eostudio_render::map::BUILTIN_SYMBOLS.len();
    let letter_index = builtin_count;
    let (selected, letter) = if let Some(index) = eostudio_render::map::BUILTIN_SYMBOLS
        .iter()
        .position(|(key, _)| *key == current)
    {
        (Some(index), "A".to_owned())
    } else if current.chars().count() == 1 {
        (Some(letter_index), current)
    } else {
        (
            Some(letter_index),
            current
                .chars()
                .next()
                .map(|ch| ch.to_string())
                .unwrap_or_else(|| "A".to_owned()),
        )
    };
    let width = 360;
    let height = if object_mode { 380 } else { 400 };
    let border = ui.scheme().window_text;
    let doc = doc_key.clone();
    let mut form = ui
        .form()
        .caption("Choose Symbol")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(move |result| {
            Msg::Schema(SchemaMsg::LayerSymbolResult {
                doc: doc.clone(),
                result,
            })
        });
    let image_w = if object_mode { 36 } else { 64 };
    let image_h = if object_mode { 20 } else { 32 };
    let mut images = ImageList::new(image_w, image_h);
    let mut items = Vec::new();
    for (key, label) in eostudio_render::map::BUILTIN_SYMBOLS {
        let image = if object_mode {
            object_marker_image(&color, key, border)
        } else {
            tile_symbol_image(&color, key)
        };
        let index = images.push(image);
        items.push(ListItem::new(*label).image(index).hint(*key));
    }
    let letter_image = if object_mode {
        object_marker_image(&color, &letter, border)
    } else {
        tile_symbol_image(&color, &letter)
    };
    let letter_image_index = images.push(letter_image);
    items.push(
        ListItem::new("Letter")
            .image(letter_image_index)
            .hint("Type one letter or symbol"),
    );
    let list_doc = doc_key.clone();
    let activate_doc = doc_key.clone();
    let list = form.add(
        ListView::new()
            .with_accessible_name("Symbols")
            .with_style(bevel::ListViewStyle::Report)
            .show_header(false)
            .row_select(true)
            .hide_selection(false)
            .row_height(if object_mode { 22 } else { 34 })
            .bounds(14, 14, width - 28, height - 122)
            .items(items)
            .with_images(images)
            .on_change(move |row| {
                Msg::Schema(SchemaMsg::LayerSymbolSelect {
                    doc: list_doc.clone(),
                    row,
                })
            })
            .on_activate(move |_| {
                Msg::Schema(SchemaMsg::LayerSymbolResult {
                    doc: activate_doc.clone(),
                    result: ModalResult::Ok,
                })
            }),
    );
    form.add(
        Label::new("Letter:")
            .show_accel_char(false)
            .bounds(14, height - 94, 70, 14),
    );
    let letter_edit_doc = doc_key.clone();
    let letter_edit = form.add(
        Edit::new(&letter)
            .with_accessible_name("Letter")
            .with_hint("One letter or symbol")
            .max_length(1)
            .bounds(88, height - 100, 60, 21)
            .on_change(move |text| {
                Msg::Schema(SchemaMsg::LayerSymbolLetter {
                    doc: letter_edit_doc.clone(),
                    text,
                })
            }),
    );
    let error = form.add(
        Label::new("")
            .show_accel_char(false)
            .text_color(ColorRole::ErrorText)
            .bounds(160, height - 98, width - 174, 28),
    );
    form.add(
        Button::new("OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 14 - 78 - 8 - 78, height - 35, 78, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23),
    );
    let dialog = SymbolDialog {
        form: form.id(),
        target: target.to_owned(),
        object_mode,
        color,
        list,
        letter_edit,
        error,
        selected,
        letter,
    };
    refresh_symbol_dialog(ui, &dialog);
    ui.focus(list);
    if let Some(state) = schema_doc_mut(app, doc_key)
        && let Some(layers) = state.layers.as_mut()
    {
        layers.symbol_dialog = Some(dialog);
    }
}

fn symbol_result(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, result: ModalResult) {
    let Some(dialog) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_mut())
        .and_then(|layers| layers.symbol_dialog.take())
    else {
        return;
    };
    if ui.form_rect(dialog.form).is_some() {
        ui.close(dialog.form);
    }
    if result != ModalResult::Ok {
        super::refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let selected = dialog.selected.unwrap_or(0);
    let value = if selected >= eostudio_render::map::BUILTIN_SYMBOLS.len() {
        let letter = dialog.letter.trim();
        let Some(ch) = letter.chars().next() else {
            status::set_message(ui, app.status, "Choose a built-in symbol or enter a letter");
            super::refresh_schema_doc(app, ui, doc_key);
            return;
        };
        ch.to_string()
    } else {
        eostudio_render::map::BUILTIN_SYMBOLS[selected].0.to_owned()
    };
    if dialog.target == "object_marker" {
        setting_changed(app, ui, doc_key, "marker_glyph", &value);
    } else if dialog.target == "dialog" {
        dialog_option(app, ui, doc_key, "symbol", &value);
        super::refresh_schema_doc(app, ui, doc_key);
    } else if let Some(row) = dialog
        .target
        .strip_prefix("tile:")
        .and_then(|row| row.parse::<usize>().ok())
    {
        tile_cell(app, ui, doc_key, row, 3, &value);
    }
}

fn focus_layer_list(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    if let Some(list) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_ref())
        .map(|layers| layers.list)
    {
        ui.focus(list);
    }
}

fn selected_layer(state: &SchemaDoc) -> Option<(LayerKind, String)> {
    state
        .layers
        .as_ref()
        .and_then(|layers| layers.selected.as_ref())
        .map(|row| (row.kind, row.key.clone()))
}

fn setting_changed(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, key: &str, value: &str) {
    let Some((kind, selected_key)) =
        schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    let command = match kind {
        LayerKind::Picture => {
            let Some(mut layer) = schema.graphic_layer(&selected_key).cloned() else {
                return;
            };
            let old_key = layer.key.clone();
            let mut layout_arg = None;
            match key {
                "name" => layer.label = value.trim().to_owned(),
                "gfx" => layer.gfx = value.to_owned(),
                "pass" => match DrawPass::parse(value) {
                    Some(pass) => layer.pass = pass,
                    None => return,
                },
                "anchor" => match Anchor::parse(value) {
                    Some(anchor) => layer.anchor = anchor,
                    None => return,
                },
                "animation" => {
                    layer.animation = AnimationRule::parse(value).unwrap_or(AnimationRule::None);
                    if layer.animation != AnimationRule::None {
                        if layer.animation_threshold == 0 {
                            layer.animation_threshold = if layer.animation == AnimationRule::Wall {
                                120
                            } else {
                                250
                            };
                        }
                        if layer.animation_frames == 0 {
                            layer.animation_frames = 4;
                        }
                    }
                }
                "offset_x" => layer.offset_x = value.parse().unwrap_or(layer.offset_x),
                "offset_y" => layer.offset_y = value.parse().unwrap_or(layer.offset_y),
                "opacity" => {
                    let percent = value
                        .parse::<i32>()
                        .unwrap_or_else(|_| opacity_percent_from_stored(layer.blend_alpha));
                    layer.blend_alpha = opacity_stored_from_percent(percent);
                }
                "order" => layer.order = value.parse().unwrap_or(layer.order),
                "resource_offset" => {
                    layer.resource_offset = value.parse().unwrap_or(layer.resource_offset)
                }
                "cell_offset_y" => {
                    layer.cell_offset_y = value.parse().unwrap_or(layer.cell_offset_y)
                }
                "threshold" => {
                    layer.animation_threshold = value.parse().unwrap_or(layer.animation_threshold);
                }
                "frames" => {
                    layer.animation_frames = value.parse().unwrap_or(layer.animation_frames)
                }
                "fill_field" => {
                    layer.fill_field = (!value.trim().is_empty()).then(|| value.to_owned())
                }
                "icon" => layer.icon = (!value.trim().is_empty()).then(|| value.trim().to_owned()),
                "spec_hidden" => layer.spec_hidden = value == "true",
                "key" => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() || Key::new(trimmed).is_err() {
                        status::set_message(
                            ui,
                            app.status,
                            "Use lowercase letters, digits, - and _ for the key",
                        );
                        super::refresh_schema_doc(app, ui, doc_key);
                        return;
                    }
                    if trimmed != layer.key {
                        layer.key = trimmed.to_owned();
                    }
                }
                "storage" => {
                    layout_arg = Some(if value.is_empty() {
                        None
                    } else {
                        Some(value.to_owned())
                    });
                }
                _ => return,
            }
            let layout = layout_arg;
            super::with_project_command(app, "maps", |project, _table| {
                SchemaCommand::update_graphic_layer(
                    project,
                    &old_key,
                    layer.clone(),
                    layout.clone(),
                )
            })
        }
        LayerKind::Objects => {
            let Some(mut layer) = schema.entity_layer(&selected_key).cloned() else {
                return;
            };
            let old_key = layer.key.clone();
            let mut layout_arg = None;
            match key {
                "name" => layer.label = value.trim().to_owned(),
                "stack" => layer.stack = value == "true",
                "marker_color" => {
                    let trimmed = value.trim();
                    if !is_hex_color(trimmed) {
                        status::set_message(ui, app.status, "Marker color must look like #e0a030");
                        super::refresh_schema_doc(app, ui, doc_key);
                        return;
                    }
                    layer.marker_color = Some(trimmed.to_owned());
                }
                "marker_glyph" => {
                    let trimmed = value.trim();
                    if trimmed.chars().count() > 2
                        && !eostudio_render::map::is_builtin_symbol(trimmed)
                    {
                        status::set_message(
                            ui,
                            app.status,
                            "Marker symbol is a built-in symbol or one letter",
                        );
                        super::refresh_schema_doc(app, ui, doc_key);
                        return;
                    }
                    layer.marker_glyph = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                }
                "requires" => {
                    layer.requires = if value.is_empty() {
                        None
                    } else if let Some((grid, flag)) = value.split_once(':') {
                        Some(eostudio_core::schema::EntityRequirement {
                            grid: grid.to_owned(),
                            flag: flag.to_owned(),
                        })
                    } else {
                        None
                    };
                }
                "key" => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() || Key::new(trimmed).is_err() {
                        status::set_message(
                            ui,
                            app.status,
                            "Use lowercase letters, digits, - and _ for the key",
                        );
                        super::refresh_schema_doc(app, ui, doc_key);
                        return;
                    }
                    if trimmed != layer.key {
                        layer.key = trimmed.to_owned();
                    }
                }
                "storage" => {
                    layout_arg = Some(if value.is_empty() {
                        None
                    } else {
                        Some(value.to_owned())
                    });
                }
                _ => return,
            }
            super::with_project_command(app, "maps", |project, _table| {
                SchemaCommand::update_entity_layer(
                    project,
                    &old_key,
                    layer.clone(),
                    layout_arg.clone(),
                )
            })
        }
        LayerKind::TileTypes => return,
    };
    match command {
        Ok(command) => {
            super::run_command(app, ui, doc_key, "maps", command, "edit map layer", |_| {});
            super::refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => {
            status::set_message(ui, app.status, error);
            super::refresh_schema_doc(app, ui, doc_key);
        }
    }
}

/// Stored `blend_alpha` 0 means no blending (fully solid); 1..=255 blends by alpha.
fn opacity_percent_from_stored(stored: u8) -> i32 {
    if stored == 0 {
        100
    } else {
        (((u32::from(stored) * 100 + 127) / 255) as i32).clamp(1, 100)
    }
}

fn opacity_stored_from_percent(percent: i32) -> u8 {
    if percent >= 100 {
        0
    } else {
        let percent = percent.clamp(1, 99);
        (((percent * 255 + 50) / 100) as u8).clamp(1, 254)
    }
}

fn icon_display_label(project: &Project, icon: &str) -> String {
    if let Some((file, resource)) = icon.rsplit_once(':') {
        format!("{} #{}", project.gfx_display_name(file), resource)
    } else {
        icon.to_owned()
    }
}

fn parse_color_hex(text: &str) -> Option<Color> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    Some(Color::new(
        channel(0..2)?,
        channel(2..4)?,
        channel(4..6)?,
        255,
    ))
}

fn color_hex(color: Color) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
}

fn swatch_for_hex(text: &str, border: Color) -> Image {
    swatch_image(
        parse_color_hex(text).unwrap_or(Color::new(0x8a, 0x8f, 0x98, 255)),
        border,
    )
}

fn color_rgb(text: &str) -> [u8; 3] {
    let color = parse_color_hex(text).unwrap_or(Color::new(0x8a, 0x8f, 0x98, 255));
    [color.r, color.g, color.b]
}

fn keyed_preview_image(mut bitmap: eostudio_render::Rgba8) -> Option<Image> {
    for pixel in bitmap.pixels.as_chunks_mut::<4>().0 {
        if pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0 {
            pixel[3] = 0;
        }
    }
    Image::from_rgba(bitmap.width, bitmap.height, bitmap.pixels).ok()
}

fn object_marker_image(color: &str, glyph: &str, border: Color) -> Image {
    crate::bitmap_source::entity_marker_image(color, glyph)
        .unwrap_or_else(|| swatch_for_hex(color, border))
}

fn tile_symbol_image(color: &str, symbol: &str) -> Image {
    keyed_preview_image(eostudio_render::map::symbol_bitmap(
        color_rgb(color),
        symbol,
    ))
    .expect("valid symbol bitmap")
}

fn tile_symbol_bitmap_image(schema: &Schema, value: i64) -> Option<Image> {
    let value = i32::try_from(value).ok()?;
    keyed_preview_image(eostudio_render::map::spec_bitmap(schema, value))
}

fn entity_marker_symbol(layer: &EntityLayerDef) -> String {
    layer
        .marker_glyph
        .clone()
        .filter(|glyph| !glyph.trim().is_empty())
        .unwrap_or_else(|| {
            layer
                .label
                .chars()
                .find(|ch| ch.is_ascii_alphanumeric())
                .map(|ch| ch.to_ascii_uppercase().to_string())
                .unwrap_or_else(|| "?".to_owned())
        })
}

#[derive(Clone, Copy)]
enum ColorTarget {
    Marker,
    Dialog,
    Tile(usize),
}

/// Opens the graphic picker for the selected picture layer's palette icon.
pub(crate) fn open_icon_picker(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some((LayerKind::Picture, key)) =
        schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    app.open_schema_layer_icon_picker(ui, doc_key.clone(), key);
}

/// Writes a picked palette icon to a picture layer and refreshes the page.
pub(crate) fn apply_layer_icon(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    layer_key: &str,
    icon: Option<String>,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(mut layer) = project
        .schema("maps")
        .and_then(|schema| schema.graphic_layer(layer_key))
        .cloned()
    else {
        return;
    };
    if layer.icon == icon {
        return;
    }
    layer.icon = icon;
    let layer_key = layer_key.to_owned();
    let command = super::with_project_command(app, "maps", move |project, _| {
        SchemaCommand::update_graphic_layer(project, &layer_key, layer.clone(), None)
    });
    match command {
        Ok(command) => {
            super::run_command(
                app,
                ui,
                doc_key,
                "maps",
                command,
                "edit palette icon",
                |_| {},
            );
            super::refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

/// Opens the application's color dialog for one of the Layers page swatches.
pub(crate) fn open_color_picker(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, target: &str) {
    let (target, initial_hex) = if target == "marker" {
        let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(schema) = project.schema("maps") else {
            return;
        };
        let Some((LayerKind::Objects, key)) =
            schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
        else {
            return;
        };
        let hex = schema
            .entity_layer(&key)
            .and_then(|layer| layer.marker_color.clone())
            .unwrap_or_else(|| "#e0a030".to_owned());
        (ColorTarget::Marker, hex)
    } else if target == "dialog" {
        let hex = schema_doc_mut(app, doc_key)
            .and_then(|state| state.layers.as_ref())
            .and_then(|layers| layers.dialog.as_ref())
            .map(|dialog| dialog.color.clone())
            .unwrap_or_else(|| "#d69a48".to_owned());
        (ColorTarget::Dialog, hex)
    } else if let Some(row) = target
        .strip_prefix("tile:")
        .and_then(|row| row.parse::<usize>().ok())
    {
        let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
            return;
        };
        let Some(schema) = project.schema("maps") else {
            return;
        };
        let Some(grid) = schema.map.as_ref().and_then(|map| {
            map.grid_layers
                .iter()
                .find(|layer| layer.role.as_deref() == Some("spec"))
                .or_else(|| map.grid_layers.first())
        }) else {
            return;
        };
        let Some(definition) = schema.enum_def(&grid.enum_name) else {
            return;
        };
        let Some((label, _)) = definition.values.iter().nth(row) else {
            return;
        };
        let hex = definition
            .attr(label, "color")
            .and_then(eostudio_core::schema::EnumAttrValue::as_str)
            .unwrap_or("#8a8f98")
            .to_owned();
        (ColorTarget::Tile(row), hex)
    } else {
        return;
    };
    let initial = parse_color_hex(&initial_hex).unwrap_or(Color::new(0, 0, 0, 255));
    let doc = doc_key.clone();
    let _ = ui.color_dialog(app.form, initial, move |picked| {
        let value = color_hex(picked);
        match target {
            ColorTarget::Marker => Msg::Schema(SchemaMsg::LayerSetting {
                doc: doc.clone(),
                key: "marker_color".into(),
                value,
            }),
            ColorTarget::Dialog => Msg::Schema(SchemaMsg::LayerDialogOption {
                doc: doc.clone(),
                key: "color".into(),
                value,
            }),
            ColorTarget::Tile(row) => Msg::Schema(SchemaMsg::LayerTileCell {
                doc: doc.clone(),
                row,
                col: 2,
                text: value,
            }),
        }
    });
}

fn is_hex_color(text: &str) -> bool {
    let Some(hex) = text.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn truncate_key(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    while out.ends_with('_') {
        out.pop();
    }
    out
}

fn slug_from_name(name: &str) -> String {
    let mut out = String::new();
    let mut previous_sep = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            previous_sep = false;
        } else if !previous_sep && !out.is_empty() {
            out.push('_');
            previous_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "layer".to_owned()
    } else if out.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        let mut prefixed = format!("layer_{out}");
        prefixed = truncate_key(&prefixed, eostudio_core::keys::MAX_KEY_LEN);
        if prefixed.is_empty() {
            "layer".to_owned()
        } else {
            prefixed
        }
    } else {
        let truncated = truncate_key(&out, eostudio_core::keys::MAX_KEY_LEN);
        if truncated.is_empty() {
            "layer".to_owned()
        } else {
            truncated
        }
    }
}

fn unique_key(schema: &Schema, base: &str) -> String {
    let exists = |key: &str| {
        schema.fields.iter().any(|field| field.name == key)
            || schema.map.as_ref().is_some_and(|map| {
                map.graphic_layers.iter().any(|layer| layer.key == key)
                    || map.grid_layers.iter().any(|layer| layer.key == key)
                    || map.entity_layers.iter().any(|layer| layer.key == key)
            })
    };
    let base = truncate_key(base, eostudio_core::keys::MAX_KEY_LEN);
    let base = if base.is_empty() {
        "layer".to_owned()
    } else {
        base
    };
    if !exists(&base) {
        return base;
    }
    let mut suffix = 2;
    loop {
        let suffix_text = format!("_{suffix}");
        let keep = eostudio_core::keys::MAX_KEY_LEN.saturating_sub(suffix_text.len());
        let stem = truncate_key(&base, keep);
        let candidate = format!("{stem}{suffix_text}");
        if !exists(&candidate) {
            return candidate;
        }
        suffix += 1;
    }
}

fn handle_action(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, action: SchemaLayerAction) {
    match action {
        SchemaLayerAction::AddPicture => open_dialog(app, ui, doc_key, DialogKind::Picture),
        SchemaLayerAction::AddObjects => open_dialog(app, ui, doc_key, DialogKind::Objects),
        SchemaLayerAction::AddTileType => open_dialog(app, ui, doc_key, DialogKind::TileType),
        SchemaLayerAction::Up => move_selected(app, ui, doc_key, -1),
        SchemaLayerAction::Down => move_selected(app, ui, doc_key, 1),
        SchemaLayerAction::Remove => remove_selected(app, ui, doc_key),
        SchemaLayerAction::AddField => {
            let Some((LayerKind::Objects, key)) =
                schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
            else {
                status::set_message(ui, app.status, "Select an objects layer first");
                return;
            };
            super::open_layer_add_field_dialog(app, ui, doc_key, &key);
        }
        SchemaLayerAction::RemoveField => remove_layer_field(app, ui, doc_key),
    }
}

fn move_selected(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, delta: i32) {
    let Some((kind, key)) = schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    let command = super::with_project_command(app, "maps", |project, _| match kind {
        LayerKind::Picture => SchemaCommand::move_graphic_layer(project, &key, delta),
        LayerKind::Objects => SchemaCommand::move_entity_layer(project, &key, delta),
        LayerKind::TileTypes => Err(SchemaEditError::InvalidMapLayer(
            "tile types do not move".to_owned(),
        )),
    });
    if let Ok(command) = command {
        super::run_command(app, ui, doc_key, "maps", command, "move map layer", |_| {});
        super::refresh_schema_doc(app, ui, doc_key);
        focus_layer_list(app, ui, doc_key);
    }
}

fn remove_selected(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some((kind, key)) = schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let count = match kind {
        LayerKind::Picture => maps_using_graphic_layer(&project, &key),
        LayerKind::Objects => maps_using_entity_layer(&project, &key),
        LayerKind::TileTypes => {
            status::set_message(ui, app.status, "Use the Enums page to remove a tile type");
            return;
        }
    };
    let label = super::schema_doc_mut(app, doc_key)
        .and_then(|state| selected_layer(state))
        .map(|_| match kind {
            LayerKind::Picture => project
                .schema("maps")
                .and_then(|schema| schema.graphic_layer(&key))
                .map(|layer| layer.label.clone())
                .unwrap_or_else(|| key.clone()),
            LayerKind::Objects => project
                .schema("maps")
                .and_then(|schema| schema.entity_layer(&key))
                .map(crate::display::entity_layer_label)
                .unwrap_or_else(|| key.clone()),
            LayerKind::TileTypes => key.clone(),
        })
        .unwrap_or_else(|| key.clone());
    let command = super::with_project_command(app, "maps", |project, _| match kind {
        LayerKind::Picture => SchemaCommand::remove_graphic_layer(project, &key),
        LayerKind::Objects => SchemaCommand::remove_entity_layer(project, &key),
        LayerKind::TileTypes => Err(SchemaEditError::InvalidMapLayer(
            "tile types do not have their own layer to remove".to_owned(),
        )),
    });
    let Ok(command) = command else {
        return;
    };
    let detail = if count == 0 {
        "No map uses this layer yet.".to_owned()
    } else if count == 1 {
        "1 map uses this layer. Undo brings its data back.".to_owned()
    } else {
        format!("{count} maps use this layer. Undo brings all their data back.")
    };
    super::show_info_dialog(
        app,
        ui,
        doc_key,
        &format!("Remove {label}"),
        &format!("Remove the layer \"{label}\" from schema/maps.toml?"),
        &detail,
        Vec::new(),
        Some("Remove"),
        Some(super::PendingEdit {
            command,
            label: "remove map layer",
        }),
    );
}

fn remove_layer_field(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey) {
    let Some((LayerKind::Objects, layer_key)) =
        schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    let Some(path) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_ref())
        .and_then(|layers| layers.selected_field.clone())
    else {
        status::set_message(ui, app.status, "Select a field to remove");
        return;
    };
    let command = super::with_project_command(app, "maps", |project, _| {
        SchemaCommand::remove_entity_field(project, &layer_key, path.clone())
    });
    match command {
        Ok(command) => {
            super::run_command(app, ui, doc_key, "maps", command, "remove field", |state| {
                if let Some(layers) = state.layers.as_mut() {
                    layers.selected_field = None;
                }
            });
            super::refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => status::set_message(ui, app.status, error),
    }
}

fn layer_field_detail(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    key: SchemaDetailKey,
    text: &str,
) {
    if key != SchemaDetailKey::Help {
        return;
    }
    let Some((LayerKind::Objects, layer_key)) =
        schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    let Some(path) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_ref())
        .and_then(|layers| layers.selected_field.clone())
    else {
        return;
    };
    let value = if text.trim().is_empty() {
        None
    } else {
        Some(text.to_owned())
    };
    let patch = eostudio_core::schema_edit::HintPatch {
        help: Some(value),
        ..Default::default()
    };
    let command = super::with_project_command(app, "maps", |project, _| {
        SchemaCommand::set_entity_field_hints(project, &layer_key, path.clone(), patch.clone())
    });
    if let Ok(command) = command {
        super::run_command(app, ui, doc_key, "maps", command, "edit field help", |_| {});
        super::refresh_schema_doc(app, ui, doc_key);
    }
}

fn layer_field_cell(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some((LayerKind::Objects, layer_key)) =
        schema_doc_mut(app, doc_key).and_then(|state| selected_layer(state))
    else {
        return;
    };
    let Some(path) = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_ref())
        .and_then(|layers| layers.field_rows.get(row).map(|meta| meta.path.clone()))
    else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    let Some(layer) = schema.entity_layer(&layer_key).cloned() else {
        return;
    };
    let Some(field) = super::locate_field(&layer.fields, path.segments()).cloned() else {
        return;
    };
    let trimmed = text.trim();
    let lowered = trimmed.to_ascii_lowercase();
    let bound = if lowered == "not exported" || trimmed.is_empty() {
        Some(None)
    } else {
        let format = map_layout_format(&schema).unwrap_or_else(|| "emf".to_owned());
        let label = super::stored_layout_label(&format).to_ascii_lowercase();
        if lowered == label || lowered == format.to_ascii_lowercase() {
            Some(Some(format))
        } else {
            None
        }
    };
    let command = super::with_project_command(app, "maps", |project, _| match col {
        FIELD_COL_NAME => {
            let new_name = trimmed.to_owned();
            if new_name.is_empty() || Key::new(&new_name).is_err() {
                return Err(SchemaEditError::InvalidFieldName(new_name));
            }
            SchemaCommand::rename_entity_field(project, &layer_key, path.clone(), &new_name)
        }
        FIELD_COL_TYPE => match parse_type_change(&schema, &field, text) {
            Ok(new_type) => SchemaCommand::change_entity_field_type(
                project,
                &layer_key,
                path.clone(),
                new_type,
                None,
            ),
            Err(error) => Err(SchemaEditError::InvalidMapLayer(error)),
        },
        FIELD_COL_BOUNDS => {
            let FieldType::Int { .. } = &field.ty else {
                return Err(SchemaEditError::InvalidMapLayer(
                    "Only whole-number fields have bounds".to_owned(),
                ));
            };
            let parse_bound =
                |part: &str| -> Option<i64> { part.trim().replace(',', "").parse().ok() };
            let bounds = if let Some((min, max)) = text.split_once("..") {
                (parse_bound(min), parse_bound(max))
            } else if let Some((min, max)) = text.split_once('-') {
                if min.trim().is_empty() {
                    (Some(0), parse_bound(max))
                } else {
                    (parse_bound(min), parse_bound(max))
                }
            } else {
                (Some(0), parse_bound(text))
            };
            let (Some(min), Some(max)) = bounds else {
                return Err(SchemaEditError::InvalidMapLayer(
                    "Bounds must look like 0..252".to_owned(),
                ));
            };
            SchemaCommand::change_entity_field_bounds(project, &layer_key, path.clone(), min, max)
        }
        FIELD_COL_DEFAULT => match parse_default(&field, text) {
            Ok(default) => {
                SchemaCommand::set_entity_field_default(project, &layer_key, path.clone(), default)
            }
            Err(error) => Err(SchemaEditError::InvalidMapLayer(format!(
                "Invalid default: {error}"
            ))),
        },
        FIELD_COL_LABEL | FIELD_COL_GROUP | FIELD_COL_TOOLTIP => {
            let value = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            let mut patch = eostudio_core::schema_edit::HintPatch::default();
            match col {
                FIELD_COL_LABEL => patch.label = Some(value),
                FIELD_COL_GROUP => patch.group = Some(value),
                FIELD_COL_TOOLTIP => patch.tooltip = Some(super::parse_check(text)),
                _ => {}
            }
            SchemaCommand::set_entity_field_hints(project, &layer_key, path.clone(), patch)
        }
        FIELD_COL_ROLES => match parse_roles(text) {
            Ok(roles) => {
                SchemaCommand::set_entity_field_roles(project, &layer_key, path.clone(), roles)
            }
            Err(error) => Err(SchemaEditError::InvalidMapLayer(format!(
                "Invalid roles: {error}"
            ))),
        },
        FIELD_COL_REF => {
            if text.trim().is_empty() || text.trim().eq_ignore_ascii_case("(none)") {
                SchemaCommand::set_entity_field_ref(project, &layer_key, path.clone(), None)
            } else if text.trim().contains(':') && text.trim().contains('=') {
                match parse_ref(text) {
                    Ok(reference) => SchemaCommand::set_entity_field_ref(
                        project,
                        &layer_key,
                        path.clone(),
                        reference,
                    ),
                    Err(error) => Err(SchemaEditError::InvalidMapLayer(error)),
                }
            } else {
                let options = field_table_options(project);
                let table = options
                    .iter()
                    .find(|(value, label)| {
                        value.eq_ignore_ascii_case(trimmed) || label.eq_ignore_ascii_case(trimmed)
                    })
                    .map(|(value, _)| value.clone())
                    .unwrap_or_else(|| trimmed.to_owned());
                SchemaCommand::set_entity_field_ref(
                    project,
                    &layer_key,
                    path.clone(),
                    Some(FieldRef::Table(table)),
                )
            }
        }
        FIELD_COL_STORED => {
            let Some(choice) = bound else {
                return Err(SchemaEditError::InvalidMapLayer(
                    "Choose Map (EMF) or Not exported".to_owned(),
                ));
            };
            SchemaCommand::set_entity_field_layout(project, &layer_key, path.clone(), choice)
        }
        FIELD_COL_WIDGET => {
            let value = (!trimmed.is_empty()).then(|| trimmed.to_owned());
            let patch = eostudio_core::schema_edit::HintPatch {
                widget: Some(value),
                ..Default::default()
            };
            SchemaCommand::set_entity_field_hints(project, &layer_key, path.clone(), patch)
        }
        _ => Err(SchemaEditError::InvalidMapLayer(
            "This cell cannot be edited".to_owned(),
        )),
    });
    match command {
        Ok(command) => {
            super::run_command(
                app,
                ui,
                doc_key,
                "maps",
                command,
                "edit layer field",
                |_| {},
            );
            super::refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => {
            status::set_message(ui, app.status, error);
            super::refresh_schema_doc(app, ui, doc_key);
        }
    }
}

fn tile_cell(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    row: usize,
    col: usize,
    text: &str,
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    let Some(grid) = schema.map.as_ref().and_then(|map| {
        map.grid_layers
            .iter()
            .find(|layer| layer.role.as_deref() == Some("spec"))
            .or_else(|| map.grid_layers.first())
    }) else {
        return;
    };
    let enum_name = grid.enum_name.clone();
    let Some(definition) = schema.enum_def(&enum_name) else {
        return;
    };
    let Some((old_label, old_value)) = definition
        .values
        .iter()
        .nth(row)
        .map(|(label, value)| (label.clone(), *value))
    else {
        return;
    };
    let trimmed = text.trim();
    let command = match col {
        0 => {
            if trimmed.is_empty() {
                status::set_message(ui, app.status, "Tile type needs a name");
                return;
            }
            let old_display = definition
                .attr(&old_label, "label")
                .and_then(eostudio_core::schema::EnumAttrValue::as_str)
                .unwrap_or(&old_label);
            if trimmed == old_display {
                return;
            }
            super::with_project_command(app, "maps", |project, _| {
                SchemaCommand::set_enum_attr(
                    project,
                    "maps",
                    &enum_name,
                    &old_label,
                    "label",
                    Some(eostudio_core::schema::EnumAttrValue::String(
                        trimmed.to_owned(),
                    )),
                )
            })
        }
        1 => {
            let Ok(value) = trimmed.parse::<i64>() else {
                status::set_message(ui, app.status, "Tile type number must be a whole number");
                return;
            };
            if value == old_value {
                return;
            }
            super::with_project_command(app, "maps", |project, _| {
                SchemaCommand::set_enum_value(project, "maps", &enum_name, &old_label, value)
            })
        }
        2 => {
            if !is_hex_color(trimmed) {
                status::set_message(ui, app.status, "Color must look like #d69a48");
                return;
            }
            super::with_project_command(app, "maps", |project, _| {
                SchemaCommand::set_enum_attr(
                    project,
                    "maps",
                    &enum_name,
                    &old_label,
                    "color",
                    Some(eostudio_core::schema::EnumAttrValue::String(
                        trimmed.to_owned(),
                    )),
                )
            })
        }
        3 => {
            if trimmed.is_empty()
                || (trimmed.chars().count() > 2
                    && !eostudio_render::map::is_builtin_symbol(trimmed))
            {
                status::set_message(
                    ui,
                    app.status,
                    "Symbol is a built-in symbol or one letter or symbol",
                );
                return;
            }
            super::with_project_command(app, "maps", |project, _| {
                SchemaCommand::set_enum_attr(
                    project,
                    "maps",
                    &enum_name,
                    &old_label,
                    "glyph",
                    Some(eostudio_core::schema::EnumAttrValue::String(
                        trimmed.to_owned(),
                    )),
                )
            })
        }
        _ => return,
    };
    match command {
        Ok(command) => {
            super::run_command(app, ui, doc_key, "maps", command, "edit tile type", |_| {});
            super::refresh_schema_doc(app, ui, doc_key);
        }
        Err(error) => {
            status::set_message(ui, app.status, error);
            super::refresh_schema_doc(app, ui, doc_key);
        }
    }
}

// ---------------------------------------------------------------------------
// Add dialogs
// ---------------------------------------------------------------------------

fn open_dialog(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, kind: DialogKind) {
    let button_text = ui.scheme().button_text;
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    let doc_clone = doc_key.clone();
    let (caption, width, height) = match kind {
        DialogKind::Picture => ("Add Picture Layer", 470, 196),
        DialogKind::Objects => ("Add Objects", 420, 156),
        DialogKind::TileType => ("Add Tile Type", 440, 246),
    };
    let mut form = ui
        .form()
        .caption(caption)
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result(move |result| {
            Msg::Schema(SchemaMsg::LayerDialogResult {
                doc: doc_clone.clone(),
                result,
            })
        });
    let name_edit = form.add(
        Edit::new("")
            .with_accessible_name("Name")
            .with_hint("Name shown in the layer list")
            .bounds(120, 16, width - 134, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::LayerDialogOption {
                        doc: doc.clone(),
                        key: "name".into(),
                        value: text,
                    })
                }
            }),
    );
    form.add(
        Label::new("Name:")
            .show_accel_char(false)
            .bounds(14, 22, 100, 14),
    );
    let mut gfx_combo = None;
    let mut gfx_options = Vec::new();
    let mut gfx = String::new();
    if kind == DialogKind::Picture {
        form.add(
            Label::new("Graphics file:")
                .show_accel_char(false)
                .bounds(14, 56, 100, 14),
        );
        let mut files: Vec<String> = (1..=26).map(|n| format!("gfx{n:03}")).collect();
        for file in project.gfx_file_names() {
            if !files.iter().any(|seen| seen == file) {
                files.push(file.to_owned());
            }
        }
        files.sort();
        for file in files {
            let mut name = project.gfx_display_name(&file);
            if name.trim().is_empty() || name == file {
                name = eostudio_core::gfx_lib::library_name_or_file(&file).to_owned();
            }
            gfx_options.push((file, name));
        }
        let labels: Vec<String> = gfx_options.iter().map(|(_, label)| label.clone()).collect();
        let values: Vec<String> = gfx_options.iter().map(|(v, _)| v.clone()).collect();
        let default_index = gfx_options
            .iter()
            .position(|(file, _)| file == "gfx003")
            .or_else(|| gfx_options.iter().position(|(file, _)| file == "gfx004"))
            .unwrap_or(0);
        gfx = gfx_options
            .get(default_index)
            .map(|(file, _)| file.clone())
            .unwrap_or_default();
        let combo = form.add(
            ComboBox::new()
                .with_accessible_name("Graphics file")
                .style(ComboStyle::DropDownList)
                .items(labels)
                .with_selected(default_index)
                .bounds(120, 50, width - 134, 21)
                .on_change(combo_values(doc_key, "gfx", values)),
        );
        gfx_combo = Some(combo);
    }
    let mut number_spin = None;
    let mut number = 0;
    let mut color_btn = None;
    let color = "#d69a48".to_owned();
    let mut symbol_btn = None;
    let symbol = "T".to_owned();
    if kind == DialogKind::TileType {
        let grid_enum = schema
            .map
            .as_ref()
            .and_then(|map| {
                map.grid_layers
                    .iter()
                    .find(|layer| layer.role.as_deref() == Some("spec"))
                    .or_else(|| map.grid_layers.first())
            })
            .map(|layer| layer.enum_name.clone())
            .unwrap_or_else(|| "TileSpec".to_owned());
        number = next_tile_type_value(&schema, &grid_enum);
        form.add(
            Label::new("Number:")
                .show_accel_char(false)
                .bounds(14, 56, 100, 14),
        );
        let spin = form.add(
            SpinEdit::new()
                .with_accessible_name("Number")
                .range(0, 255)
                .with_value(clamp_i32(number))
                .bounds(120, 50, 80, 21)
                .on_change({
                    let doc = doc_key.clone();
                    move |value| {
                        Msg::Schema(SchemaMsg::LayerDialogOption {
                            doc: doc.clone(),
                            key: "number".into(),
                            value: value.to_string(),
                        })
                    }
                }),
        );
        number_spin = Some(spin);
        form.add(
            Label::new("Color:")
                .show_accel_char(false)
                .bounds(14, 90, 100, 14),
        );
        let button = form.add(
            Button::new("")
                .with_accessible_name("Tile color")
                .with_hint("Choose the tile marker color")
                .image(swatch_for_hex(&color, button_text))
                .bounds(120, 84, 60, 21)
                .on_click(Msg::Schema(SchemaMsg::LayerColorPick {
                    doc: doc_key.clone(),
                    target: "dialog".into(),
                })),
        );
        color_btn = Some(button);
        form.add(
            Label::new("Symbol:")
                .show_accel_char(false)
                .bounds(14, 124, 100, 14),
        );
        let button = form.add(
            Button::new("")
                .with_accessible_name("Tile symbol")
                .with_hint("Choose the tile symbol")
                .image(tile_symbol_image(&color, &symbol))
                .bounds(120, 118, 96, 32)
                .on_click(Msg::Schema(SchemaMsg::LayerSymbolPick {
                    doc: doc_key.clone(),
                    target: "dialog".into(),
                })),
        );
        symbol_btn = Some(button);
    }
    let error = form.add(
        Label::new("")
            .show_accel_char(false)
            .word_wrap(true)
            .text_color(ColorRole::ErrorText)
            .bounds(14, height - 66, width - 28, 28),
    );
    let ok = form.add(
        Button::new("OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 14 - 78 - 8 - 78, height - 35, 78, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 14 - 78, height - 35, 78, 23),
    );
    form.ui().focus(name_edit);
    let dialog = LayerDialog {
        kind,
        name_edit,
        gfx_combo,
        number_spin,
        color_btn,
        symbol_btn,
        error,
        ok,
        name: String::new(),
        gfx,
        gfx_options,
        number,
        color,
        symbol,
    };
    refresh_dialog(ui, &dialog, &schema, &project);
    if let Some(state) = schema_doc_mut(app, doc_key)
        && let Some(layers) = state.layers.as_mut()
    {
        layers.dialog = Some(dialog);
    }
}

fn refresh_dialog(ui: &mut Ui<Msg>, dialog: &LayerDialog, schema: &Schema, project: &Project) {
    let error = dialog_error(dialog, schema, project);
    ui[dialog.error].set_caption(error.clone().unwrap_or_default());
    ui[dialog.ok].set_enabled(error.is_none());
    if let Some(combo) = dialog.gfx_combo {
        let index = dialog
            .gfx_options
            .iter()
            .position(|(file, _)| *file == dialog.gfx);
        if ui[combo].selected() != index {
            ui[combo].set_selected(index);
        }
    }
    if let Some(spin) = dialog.number_spin {
        let number = clamp_i32(dialog.number);
        if ui[spin].value() != number && !ui.has_focus(spin) {
            ui[spin].set_value(number);
        }
    }
    if let Some(button) = dialog.color_btn {
        let button_text = ui.scheme().button_text;
        ui[button].set_image(Some(swatch_for_hex(&dialog.color, button_text)));
    }
    if let Some(button) = dialog.symbol_btn {
        ui[button].set_image(Some(tile_symbol_image(&dialog.color, &dialog.symbol)));
    }
}

fn dialog_error(dialog: &LayerDialog, schema: &Schema, _project: &Project) -> Option<String> {
    let name = dialog.name.trim();
    if name.is_empty() {
        return Some("Enter a name.".to_owned());
    }
    match dialog.kind {
        DialogKind::Picture => {
            if dialog.gfx.is_empty() {
                return Some("Choose a graphics file.".to_owned());
            }
        }
        DialogKind::Objects => {}
        DialogKind::TileType => {
            if dialog.number < 0 || dialog.number > 255 {
                return Some("Choose a number from 0 to 255.".to_owned());
            }
            if !is_hex_color(dialog.color.trim()) {
                return Some("Color must look like #d69a48.".to_owned());
            }
            let symbol = dialog.symbol.trim();
            if symbol.is_empty()
                || (symbol.chars().count() > 2 && !eostudio_render::map::is_builtin_symbol(symbol))
            {
                return Some("Symbol is a built-in symbol or one letter or symbol.".to_owned());
            }
            if let Some(grid) = schema.map.as_ref().and_then(|map| {
                map.grid_layers
                    .iter()
                    .find(|layer| layer.role.as_deref() == Some("spec"))
                    .or_else(|| map.grid_layers.first())
            }) && let Some(definition) = schema.enum_def(&grid.enum_name)
                && definition
                    .values
                    .values()
                    .any(|value| *value == dialog.number)
            {
                return Some(format!("Number {} is already used.", dialog.number));
            }
        }
    }
    None
}

fn dialog_option(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, key: &str, value: &str) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    let Some(state) = schema_doc_mut(app, doc_key) else {
        return;
    };
    let Some(dialog) = state
        .layers
        .as_mut()
        .and_then(|layers| layers.dialog.as_mut())
    else {
        return;
    };
    match key {
        "name" => dialog.name = value.to_owned(),
        "gfx" => dialog.gfx = value.to_owned(),
        "number" => dialog.number = value.parse().unwrap_or(dialog.number),
        "color" => dialog.color = value.to_owned(),
        "symbol" => dialog.symbol = value.to_owned(),
        _ => {}
    }
    if let Some(layers) = state.layers.as_ref()
        && let Some(dialog) = layers.dialog.as_ref()
    {
        refresh_dialog(ui, dialog, &schema, &project);
    }
}

fn dialog_result(app: &mut App, ui: &mut Ui<Msg>, doc_key: &DocKey, result: ModalResult) {
    let dialog = schema_doc_mut(app, doc_key)
        .and_then(|state| state.layers.as_mut())
        .and_then(|layers| layers.dialog.take());
    let Some(dialog) = dialog else {
        return;
    };
    if result != ModalResult::Ok {
        super::refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(schema) = project.schema("maps").cloned() else {
        return;
    };
    if let Some(error) = dialog_error(&dialog, &schema, &project) {
        status::set_message(ui, app.status, error);
        super::refresh_schema_doc(app, ui, doc_key);
        return;
    }
    let name = dialog.name.trim().to_owned();
    let key = unique_key(&schema, &slug_from_name(&name));
    let layout = map_layout_format(&schema);
    let command = match dialog.kind {
        DialogKind::Picture => {
            let mut layer = eostudio_core::schema_edit::default_graphic_layer(
                key.clone(),
                name.clone(),
                dialog.gfx.clone(),
            );
            layer.icon = None;
            super::with_project_command(app, "maps", |project, _| {
                SchemaCommand::add_graphic_layer(project, layer.clone(), layout.clone())
            })
        }
        DialogKind::Objects => {
            let layer = eostudio_core::schema_edit::default_entity_layer(key.clone(), name.clone());
            super::with_project_command(app, "maps", |project, _| {
                SchemaCommand::add_entity_layer(project, layer.clone(), layout.clone())
            })
        }
        DialogKind::TileType => {
            let variant = slug_from_name(&name);
            let grid_key = schema
                .map
                .as_ref()
                .and_then(|map| {
                    map.grid_layers
                        .iter()
                        .find(|layer| layer.role.as_deref() == Some("spec"))
                        .or_else(|| map.grid_layers.first())
                })
                .map(|layer| layer.key.clone())
                .unwrap_or_else(|| "specs".to_owned());
            let icon = (0..=255)
                .contains(&dialog.number)
                .then(|| format!("gfx000:{}", 200 + dialog.number));
            let variant_clone = variant.clone();
            let label = name.clone();
            let color = dialog.color.trim().to_owned();
            let symbol = dialog.symbol.trim().to_owned();
            let value = dialog.number;
            super::with_project_command(app, "maps", move |project, _| {
                SchemaCommand::add_tile_type(
                    project,
                    &grid_key,
                    &label,
                    &variant_clone,
                    value,
                    &color,
                    &symbol,
                    icon.clone(),
                )
            })
        }
    };
    let label = match dialog.kind {
        DialogKind::Picture => "add picture layer",
        DialogKind::Objects => "add objects layer",
        DialogKind::TileType => "add tile type",
    };
    let kind = match dialog.kind {
        DialogKind::Picture => LayerKind::Picture,
        DialogKind::Objects => LayerKind::Objects,
        DialogKind::TileType => LayerKind::TileTypes,
    };
    match command {
        Ok(command) => {
            let key_for_select = if dialog.kind == DialogKind::TileType {
                schema
                    .map
                    .as_ref()
                    .and_then(|map| {
                        map.grid_layers
                            .iter()
                            .find(|layer| layer.role.as_deref() == Some("spec"))
                            .or_else(|| map.grid_layers.first())
                    })
                    .map(|layer| layer.key.clone())
                    .unwrap_or_else(|| "specs".to_owned())
            } else {
                key
            };
            super::run_command(app, ui, doc_key, "maps", command, label, move |state| {
                if let Some(layers) = state.layers.as_mut() {
                    layers.selected = Some(LayerRef {
                        kind,
                        key: key_for_select.clone(),
                    });
                }
            });
            super::refresh_schema_doc(app, ui, doc_key);
            focus_layer_list(app, ui, doc_key);
        }
        Err(error) => {
            status::set_message(ui, app.status, error);
            super::refresh_schema_doc(app, ui, doc_key);
        }
    }
}
