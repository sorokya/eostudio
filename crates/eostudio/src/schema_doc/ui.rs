//! Widgets, refresh and layout for the schema editor document.

use bevel::{
    Button, Canvas, CheckBox, ColorRole, Column, ComboBox, ComboStyle, Edit, Grid, GridColumn,
    Handle, Image, ImageList, Label, LinkLabel, ListBox, ListItem, ListView, ListViewStyle, Memo,
    PageControl, Panel, Point, Rect, ScrollBars, ScrollBox, TabSheet, TextColor, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, record_icon};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value, refs_to_ids};
use eostudio_core::schema::{BuildKind, Field, FieldType, Role, Schema};
use eostudio_core::schema_edit::{SchemaFieldPath, encode_sample};

use super::{
    DETAIL_EDIT_KEYS, DETAIL_EDIT_LABELS, DETAIL_HELP_LABEL, FIELD_COL_COUNT, FIELD_COL_LABEL,
    FieldRowMeta, SampleRecordRow, SchemaDoc, TAB_CAPTIONS, TAB_ENUMS, TAB_FIELDS, TAB_GROUPS,
    TAB_LAYOUTS, TAB_SAMPLE, field_group_options, field_ref_display, field_store_options,
    field_table_options, field_type_display, field_type_options, flatten_fields, flatten_layout,
    format_attr_value, format_condition, format_default, format_default_toml, format_field_bounds,
    format_ref, format_roles, header_role_plain, layers, layout_encoding_plain, locate_field,
    scalar_encoding_plain, stored_layout_label,
};
use crate::app_colors::AppColors;
use crate::msg::{Msg, SchemaMsg};

fn fields_columns(project: &Project, schema: Option<&Schema>) -> Vec<GridColumn> {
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

fn label(text: &str, bold: bool) -> Label {
    Label::new(text)
        .auto_size(false)
        .show_accel_char(false)
        .bold(bold)
}

/// Builds the widget tree for a schema document.
pub(super) fn build(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    doc_key: &crate::documents::DocKey,
    table: &str,
    project: &Project,
    thumbs: Option<&ThumbService>,
    bitmaps: Option<&crate::bitmap_source::AppBitmapSource>,
) -> SchemaDoc {
    let is_map = project
        .schema(table)
        .is_some_and(|schema| schema.map.is_some());
    let pages = ui.add(
        root,
        PageControl::new()
            .ctrl_tab_pages(false)
            .with_accessible_name("Schema tabs")
            .align(bevel::Align::Client)
            .on_change({
                let doc = doc_key.clone();
                move |index| {
                    Msg::Schema(SchemaMsg::TabSelected {
                        doc: doc.clone(),
                        index,
                    })
                }
            }),
    );
    let mut scrolls_vec = Vec::new();
    let mut sheets_vec = Vec::new();
    let captions: Vec<&'static str> = if is_map {
        vec![
            "Fields",
            "Layers",
            "Groups",
            "Enums",
            "File Layouts",
            "Sample Record",
        ]
    } else {
        TAB_CAPTIONS.to_vec()
    };
    for caption in &captions {
        let sheet = ui.add(pages, TabSheet::new(*caption));
        let scroll = ui.add(
            sheet,
            ScrollBox::new()
                .align(bevel::Align::Client)
                .bounds(0, 0, 640, 200),
        );
        sheets_vec.push(sheet);
        scrolls_vec.push(scroll);
    }
    let tab_scroll = |semantic: usize| -> Handle<ScrollBox> {
        let index = if is_map && semantic >= TAB_GROUPS {
            semantic + 1
        } else {
            semantic
        };
        scrolls_vec[index]
    };
    let scrolls: Vec<Handle<ScrollBox>> = scrolls_vec.clone();

    // A hidden resize probe reports the document's client width so the tabs
    // can switch between side-by-side and stacked layouts.
    let probe_doc = doc_key.clone();
    ui.add(
        root,
        Canvas::new()
            .visible(false)
            .anchors(
                bevel::Anchors::LEFT
                    | bevel::Anchors::RIGHT
                    | bevel::Anchors::TOP
                    | bevel::Anchors::BOTTOM,
            )
            .bounds(0, 0, 1, 1)
            .on_resize(move |_size| {
                Msg::Schema(SchemaMsg::Resize {
                    doc: probe_doc.clone(),
                    width: 0,
                    height: 0,
                })
            }),
    );

    // Fields tab.
    let fields_btn = |caption: &str, message: SchemaMsg| {
        Button::new(caption)
            .bounds(0, 0, 90, 22)
            .on_click(Msg::Schema(message))
    };
    let add_field_btn = ui.add(
        tab_scroll(TAB_FIELDS),
        fields_btn(
            "Add Field...",
            SchemaMsg::AddField {
                doc: doc_key.clone(),
                name: None,
            },
        ),
    );
    let remove_field_btn = ui.add(
        tab_scroll(TAB_FIELDS),
        fields_btn(
            "Remove",
            SchemaMsg::RemoveField {
                doc: doc_key.clone(),
            },
        ),
    );
    let description_label = ui.add(
        tab_scroll(TAB_FIELDS),
        label("Description:", false).bounds(0, 0, 70, 14),
    );
    let description_edit = ui.add(
        tab_scroll(TAB_FIELDS),
        Edit::new("")
            .with_accessible_name("Description")
            .with_hint("Schema description (shown in empty record editors)")
            .bounds(0, 0, 200, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::Description {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let label_label = ui.add(
        tab_scroll(TAB_FIELDS),
        label("Record type:", false).bounds(0, 0, 72, 14),
    );
    let label_edit = ui.add(
        tab_scroll(TAB_FIELDS),
        Edit::new("")
            .with_accessible_name("Record type name")
            .with_hint("Name shown in the project tree, for example Pets")
            .bounds(0, 0, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::Label {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let singular_label = ui.add(
        tab_scroll(TAB_FIELDS),
        label("One of them:", false).bounds(0, 0, 72, 14),
    );
    let singular_edit = ui.add(
        tab_scroll(TAB_FIELDS),
        Edit::new("")
            .with_accessible_name("One of them")
            .with_hint("Name of one record, for example Pet")
            .bounds(0, 0, 120, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::Singular {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let icon_names = crate::dialogs::record_type::icons_for_combo_with_current(
        project
            .schema(table)
            .and_then(|schema| schema.icon.as_deref()),
    );
    let icon_label = ui.add(
        tab_scroll(TAB_FIELDS),
        label("Icon:", false).bounds(0, 0, 32, 14),
    );
    let icon_combo = ui.add(
        tab_scroll(TAB_FIELDS),
        ComboBox::new()
            .with_accessible_name("Table icon")
            .style(ComboStyle::DropDownList)
            .with_hint("Picture shown in the project tree")
            .items(
                std::iter::once("(App default)".to_owned()).chain(
                    icon_names
                        .iter()
                        .map(|name| crate::dialogs::record_type::icon_display_label(name)),
                ),
            )
            .row_images(
                std::iter::once(None).chain(crate::dialogs::record_type::icon_images(&icon_names)),
            )
            .bounds(0, 0, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Schema(SchemaMsg::Icon {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let fields_grid = ui.add(
        tab_scroll(TAB_FIELDS),
        Grid::new()
            .with_accessible_name("Fields")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 600, 300)
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::SelectField {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::FieldCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );
    ui[fields_grid].set_columns(fields_columns(project, project.schema(table)));
    let detail_scroll = ui.add(
        tab_scroll(TAB_FIELDS),
        ScrollBox::new().bounds(0, 0, 300, 120),
    );
    let detail_title = ui.add(
        detail_scroll,
        label("Select a field", true).bounds(0, 0, 200, 16),
    );
    let detail_label_handles: Vec<Handle<Label>> = std::iter::once(DETAIL_HELP_LABEL)
        .chain(DETAIL_EDIT_LABELS.iter().copied())
        .map(|caption| ui.add(detail_scroll, label(caption, false).bounds(0, 0, 80, 14)))
        .collect();
    let detail_help = ui.add(
        detail_scroll,
        Memo::new("")
            .with_accessible_name("Field help")
            .word_wrap(true)
            .with_scroll_bars(ScrollBars::Vertical)
            .with_hint("Help text shown in the editor help strip for this field")
            .bounds(0, 0, 180, 46)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::FieldDetail {
                        doc: doc.clone(),
                        key: crate::msg::SchemaDetailKey::Help,
                        text,
                    })
                }
            }),
    );
    let detail_edit_handles: Vec<Handle<Edit<Msg>>> = DETAIL_EDIT_KEYS
        .iter()
        .enumerate()
        .map(|(index, key)| {
            let key = *key;
            let doc = doc_key.clone();
            let name = DETAIL_EDIT_LABELS
                .get(index)
                .map(|label| label.trim_end_matches(':'))
                .unwrap_or_default();
            ui.add(
                detail_scroll,
                Edit::new("")
                    .with_accessible_name(name)
                    .bounds(0, 0, 180, 21)
                    .on_change(move |text| {
                        Msg::Schema(SchemaMsg::FieldDetail {
                            doc: doc.clone(),
                            key,
                            text,
                        })
                    }),
            )
        })
        .collect();
    let detail_labels: [Handle<Label>; 9] = detail_label_handles.try_into().expect("nine labels");
    let detail_edits: [Handle<Edit<Msg>>; 8] = detail_edit_handles.try_into().expect("eight edits");
    let cases_label = ui.add(detail_scroll, label("Cases", true).bounds(0, 0, 100, 14));
    let add_case_btn = ui.add(
        detail_scroll,
        Button::new("Add Case")
            .bounds(0, 0, 70, 22)
            .on_click(Msg::Schema(SchemaMsg::AddCase {
                doc: doc_key.clone(),
            })),
    );
    let remove_case_btn = ui.add(
        detail_scroll,
        Button::new("Remove Case")
            .bounds(0, 0, 84, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveCase {
                doc: doc_key.clone(),
            })),
    );
    let cases_grid = ui.add(
        detail_scroll,
        Grid::new()
            .with_accessible_name("Cases")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 400, 160)
            .column(GridColumn::new("When").with_width(125))
            .column(GridColumn::new("Label").with_width(90))
            .column(GridColumn::new("Help").with_width(130))
            .column(GridColumn::new("Unit").with_width(55))
            .column(GridColumn::new("Ref").with_width(72))
            .column(GridColumn::new("Widget").with_width(62))
            .column(GridColumn::new("Labels").with_width(110))
            .column(GridColumn::new("Roles").with_width(110))
            .column(GridColumn::new("Min").with_width(48))
            .column(GridColumn::new("Max").with_width(48))
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::SelectCase {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::CaseCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );

    // Groups tab.
    let new_group_edit = ui.add(
        tab_scroll(TAB_GROUPS),
        Edit::new("")
            .with_accessible_name("New group")
            .with_hint("New group name")
            .bounds(0, 0, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::NewGroup {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let add_group_btn = ui.add(
        tab_scroll(TAB_GROUPS),
        Button::new("Add Group")
            .bounds(0, 0, 80, 22)
            .on_click(Msg::Schema(SchemaMsg::AddGroup {
                doc: doc_key.clone(),
            })),
    );
    let remove_group_btn = ui.add(
        tab_scroll(TAB_GROUPS),
        Button::new("Remove")
            .bounds(0, 0, 76, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveGroup {
                doc: doc_key.clone(),
            })),
    );
    let groups_grid = ui.add(
        tab_scroll(TAB_GROUPS),
        Grid::new()
            .with_accessible_name("Groups")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 500, 300)
            .column(GridColumn::new("Name").with_width(130))
            .column(GridColumn::new("Help").with_width(190))
            .column(GridColumn::new("Applies").with_width(140))
            .column(GridColumn::new("Detail label").with_width(130))
            .column(GridColumn::new("Detail help").with_width(180))
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::GroupCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );

    // Enums tab.
    let enum_pick_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Choice list:", false).bounds(0, 0, 64, 14),
    );
    let enum_combo = ui.add(
        tab_scroll(TAB_ENUMS),
        ComboBox::new()
            .with_accessible_name("Choice list")
            .style(ComboStyle::DropDownList)
            .with_hint("Choice list to edit")
            .bounds(0, 0, 180, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Schema(SchemaMsg::SelectEnum {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let enum_layers_link = ui.add(
        tab_scroll(TAB_ENUMS),
        LinkLabel::new("Tile types are easier to edit on the Layers page")
            .with_hint("Open the Layers page to edit tile types")
            .bounds(0, 0, 360, 16)
            .on_click(Msg::Schema(SchemaMsg::OpenLayers {
                doc: doc_key.clone(),
            })),
    );
    let enum_name_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Name:", false).bounds(0, 0, 40, 14),
    );
    let enum_name_edit = ui.add(
        tab_scroll(TAB_ENUMS),
        Edit::new("")
            .with_accessible_name("Choice list name")
            .with_hint("Name used by schema fields")
            .bounds(0, 0, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::EnumName {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let rename_enum_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Rename")
            .bounds(0, 0, 60, 22)
            .on_click(Msg::Schema(SchemaMsg::RenameEnum {
                doc: doc_key.clone(),
            })),
    );
    let add_enum_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Add Choice List")
            .bounds(0, 0, 104, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnum {
                doc: doc_key.clone(),
            })),
    );
    let remove_enum_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Remove Choice List")
            .bounds(0, 0, 116, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnum {
                doc: doc_key.clone(),
            })),
    );
    let values_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Values", true).bounds(0, 0, 100, 14),
    );
    let new_value_label_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Value:", false).bounds(0, 0, 40, 14),
    );
    let new_value_label_edit = ui.add(
        tab_scroll(TAB_ENUMS),
        Edit::new("")
            .with_accessible_name("New value name")
            .with_hint("New value name")
            .bounds(0, 0, 120, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::NewValueLabel {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let new_value_id_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Number:", false).bounds(0, 0, 52, 14),
    );
    let new_value_id_edit = ui.add(
        tab_scroll(TAB_ENUMS),
        Edit::new("")
            .with_accessible_name("New value number")
            .with_hint("Stored number")
            .bounds(0, 0, 60, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::NewValueId {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let add_value_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Add Value")
            .bounds(0, 0, 76, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnumValue {
                doc: doc_key.clone(),
            })),
    );
    let remove_value_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Remove Value")
            .bounds(0, 0, 92, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnumValue {
                doc: doc_key.clone(),
            })),
    );
    let values_grid = ui.add(
        tab_scroll(TAB_ENUMS),
        Grid::new()
            .with_accessible_name("Choice values")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 500, 180)
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::SelectEnumValue {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::EnumValueCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );
    let flags_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Flags", true).bounds(0, 0, 160, 14),
    );
    let flags_list = ui.add(
        tab_scroll(TAB_ENUMS),
        ListBox::new()
            .with_accessible_name("Flags")
            .bounds(0, 0, 200, 48)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Schema(SchemaMsg::SelectFlag {
                        doc: doc.clone(),
                        row: row.unwrap_or(usize::MAX),
                    })
                }
            }),
    );
    let flag_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("New flag:", false).bounds(0, 0, 58, 14),
    );
    let flag_edit = ui.add(
        tab_scroll(TAB_ENUMS),
        Edit::new("")
            .with_accessible_name("New flag")
            .with_placeholder("New flag")
            .with_hint("New flag name")
            .bounds(0, 0, 150, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::NewFlag {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let add_flag_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Add Flag")
            .bounds(0, 0, 70, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnumFlag {
                doc: doc_key.clone(),
            })),
    );
    let remove_flag_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Remove Flag")
            .bounds(0, 0, 88, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnumFlag {
                doc: doc_key.clone(),
            })),
    );
    let attrs_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Attributes", true).bounds(0, 0, 200, 14),
    );
    let attrs_grid = ui.add(
        tab_scroll(TAB_ENUMS),
        Grid::new()
            .with_accessible_name("Attributes")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 400, 120)
            .column(GridColumn::new("Attribute").with_width(150).read_only())
            .column(GridColumn::new("Value").with_width(250))
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::AttrCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );
    let attr_name_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Name:", false).bounds(0, 0, 40, 14),
    );
    let attr_edit = ui.add(
        tab_scroll(TAB_ENUMS),
        Edit::new("")
            .with_accessible_name("Attribute name")
            .with_hint("Attribute name")
            .bounds(0, 0, 90, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::NewAttrName {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let attr_value_label = ui.add(
        tab_scroll(TAB_ENUMS),
        label("Value:", false).bounds(0, 0, 40, 14),
    );
    let attr_value_edit = ui.add(
        tab_scroll(TAB_ENUMS),
        Edit::new("")
            .with_accessible_name("Attribute value")
            .with_hint("Attribute value")
            .bounds(0, 0, 70, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::NewAttrValue {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let add_attr_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Add Attribute")
            .bounds(0, 0, 92, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnumAttr {
                doc: doc_key.clone(),
            })),
    );
    let remove_attr_btn = ui.add(
        tab_scroll(TAB_ENUMS),
        Button::new("Remove Attribute")
            .bounds(0, 0, 110, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnumAttr {
                doc: doc_key.clone(),
            })),
    );

    // Layouts tab.
    let layout_combo = ui.add(
        tab_scroll(TAB_LAYOUTS),
        ComboBox::new()
            .with_accessible_name("Layout")
            .style(ComboStyle::DropDownList)
            .with_hint("Binary layout to inspect")
            .bounds(0, 0, 220, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Schema(SchemaMsg::SelectLayout {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let layout_summary = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("", false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 16),
    );
    let layout_encodings_summary = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("", false)
            .word_wrap(true)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 16),
    );
    let layout_up_btn = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Button::new("Up")
            .bounds(0, 0, 54, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutMove {
                doc: doc_key.clone(),
                row: usize::MAX,
                delta: -1,
            })),
    );
    let layout_down_btn = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Button::new("Down")
            .bounds(0, 0, 58, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutMove {
                doc: doc_key.clone(),
                row: usize::MAX,
                delta: 1,
            })),
    );
    let layout_insert_btn = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Button::new("Insert")
            .bounds(0, 0, 62, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutInsert {
                doc: doc_key.clone(),
            })),
    );
    let layout_remove_btn = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Button::new("Remove")
            .bounds(0, 0, 72, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutRemove {
                doc: doc_key.clone(),
            })),
    );
    let layout_grid = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Grid::new()
            .with_accessible_name("Layout items")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 500, 320)
            .column(GridColumn::new("Item").with_width(130).read_only())
            .column(GridColumn::new("Field").with_width(110))
            .column(GridColumn::new("Encoding").with_width(160))
            .column(
                GridColumn::new("Length / Count")
                    .with_width(120)
                    .read_only(),
            )
            .column(GridColumn::new("Reserved").with_width(70).check())
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::SelectLayoutItem {
                        doc: doc.clone(),
                        row,
                    })
                }
            })
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::LayoutCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );

    let layout_file_label = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("File:", false).bounds(0, 0, 30, 14),
    );
    let layout_file_edit = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Edit::new("")
            .with_accessible_name("File name")
            .with_hint("Project-relative data file path, for example pub/pets001.epf")
            .bounds(0, 0, 200, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::LayoutFile {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let layout_split_label = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("New part after:", false).bounds(0, 0, 88, 14),
    );
    let layout_split_edit = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Edit::new("")
            .with_accessible_name("Split after records")
            .with_hint("Start a new numbered file after this many records; empty for one file")
            .bounds(0, 0, 56, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::LayoutSplit {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let layout_builds_label = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("Builds:", false).bounds(0, 0, 44, 14),
    );
    let mut layout_builds_checks = Vec::new();
    for (title, build) in [
        ("Server", BuildKind::Server),
        ("Client", BuildKind::Client),
        ("EOSERV", BuildKind::Eoserv),
        ("Deep", BuildKind::Deep),
        ("REOSERV", BuildKind::Reoserv),
    ] {
        let check = ui.add(
            tab_scroll(TAB_LAYOUTS),
            CheckBox::new(title)
                .with_accessible_name(title)
                .with_hint("Include this file in the build")
                .checked(true)
                .bounds(0, 0, 50, 17)
                .on_change({
                    let doc = doc_key.clone();
                    move |on| {
                        Msg::Schema(SchemaMsg::LayoutBuildToggle {
                            doc: doc.clone(),
                            build,
                            on,
                        })
                    }
                }),
        );
        layout_builds_checks.push(check);
    }
    let layout_builds_checks: [Handle<CheckBox<Msg>>; 5] = layout_builds_checks
        .try_into()
        .expect("five build check boxes");
    let layout_header_label = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("File Header", true).bounds(0, 0, 100, 14),
    );
    let layout_magic_label = ui.add(
        tab_scroll(TAB_LAYOUTS),
        label("Magic:", false).bounds(0, 0, 44, 14),
    );
    let layout_header_magic_edit = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Edit::new("")
            .with_accessible_name("Header magic")
            .with_hint("Three-letter file signature, e.g. EIF")
            .bounds(0, 0, 110, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Schema(SchemaMsg::LayoutHeaderMagic {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let layout_header_add_btn = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Button::new("Add Header")
            .bounds(0, 0, 86, 22)
            .on_click(Msg::Schema(SchemaMsg::HeaderAdd {
                doc: doc_key.clone(),
            })),
    );
    let layout_header_remove_btn = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Button::new("Remove Header")
            .bounds(0, 0, 100, 22)
            .on_click(Msg::Schema(SchemaMsg::HeaderRemove {
                doc: doc_key.clone(),
            })),
    );
    let layout_header_grid = ui.add(
        tab_scroll(TAB_LAYOUTS),
        Grid::new()
            .with_accessible_name("File header")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 400, 90)
            .column(GridColumn::new("Role").with_width(120))
            .column(GridColumn::new("Encoding").with_width(130))
            .column(GridColumn::new("Name").with_width(180))
            .on_edit({
                let doc = doc_key.clone();
                move |row, col, text| {
                    Msg::Schema(SchemaMsg::HeaderCell {
                        doc: doc.clone(),
                        row,
                        col,
                        text,
                    })
                }
            }),
    );

    // Sample tab.
    let mut sample_images = ImageList::new(16, 16);
    let _ = sample_images.add(&table_icon(table));
    let sample_records = ui.add(
        tab_scroll(TAB_SAMPLE),
        ListView::new()
            .with_accessible_name("Sample records")
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .show_header(true)
            .with_images(sample_images.clone())
            .column(Column::new("Record").with_width(180))
            .bounds(0, 0, 210, 300)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Schema(SchemaMsg::SelectSampleRecord {
                        doc: doc.clone(),
                        row: row.unwrap_or(usize::MAX),
                    })
                }
            }),
    );
    let sample_layout_label = ui.add(
        tab_scroll(TAB_SAMPLE),
        label("Layout:", false).bounds(0, 0, 48, 14),
    );
    let sample_layout_combo = ui.add(
        tab_scroll(TAB_SAMPLE),
        ComboBox::new()
            .with_accessible_name("Sample layout")
            .style(ComboStyle::DropDownList)
            .with_hint("Layout used to encode the sample record")
            .bounds(0, 0, 160, 21)
            .on_change({
                let doc = doc_key.clone();
                move |row| {
                    Msg::Schema(SchemaMsg::SelectSampleLayout {
                        doc: doc.clone(),
                        row: row.unwrap_or(0),
                    })
                }
            }),
    );
    let sample_info = ui.add(
        tab_scroll(TAB_SAMPLE),
        label("", false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 16),
    );
    let sample_error = ui.add(
        tab_scroll(TAB_SAMPLE),
        label("", false)
            .text_color(ColorRole::ErrorText)
            .bounds(0, 0, 200, 16)
            .visible(false),
    );
    let sample_hex = ui.add(
        tab_scroll(TAB_SAMPLE),
        Canvas::new()
            .color(AppColors::from_scheme(ui.scheme()).surface)
            .bounds(0, 0, 300, 200),
    );
    let sample_fields_grid = ui.add(
        tab_scroll(TAB_SAMPLE),
        Grid::new()
            .with_accessible_name("Sample fields")
            .row_select(true)
            .indicator(false)
            .with_row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .bounds(0, 0, 220, 200)
            .column(GridColumn::new("Field").with_width(130).read_only())
            .column(GridColumn::new("Range").with_width(64).read_only())
            .column(GridColumn::new("Bytes").with_width(110).read_only())
            .on_select({
                let doc = doc_key.clone();
                move |row, _col| {
                    Msg::Schema(SchemaMsg::SelectSampleField {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );

    let layers_state = if is_map {
        Some(layers::build(
            ui,
            scrolls[1],
            doc_key,
            project,
            project.schema(table),
            bitmaps,
        ))
    } else {
        None
    };
    let mut state = SchemaDoc {
        table: table.to_owned(),
        doc: doc_key.clone(),
        root,
        pages,
        is_map_schema: is_map,
        tab_captions: captions,
        sheets: sheets_vec,
        scrolls,
        layers: layers_state,
        width: 900,
        height: 600,
        active_tab: 0,
        fields_grid,
        field_rows: Vec::new(),
        field_stored: Vec::new(),
        selected_field: None,
        detail_scroll,
        detail_title,
        detail_labels,
        detail_help,
        detail_edits,
        description_label,
        description_edit,
        label_label,
        label_edit,
        singular_label,
        singular_edit,
        icon_label,
        icon_combo,
        icon_names,
        cases_label,
        cases_grid,
        cases: Vec::new(),
        selected_case: None,
        add_field_btn,
        remove_field_btn,
        add_case_btn,
        remove_case_btn,
        groups_grid,
        group_names: Vec::new(),
        new_group_edit,
        new_group: String::new(),
        add_group_btn,
        remove_group_btn,
        enum_layers_link,
        enum_tile_link_visible: false,
        enum_pick_label,
        enum_combo,
        enum_name_label,
        enum_name_edit,
        enum_name_text: String::new(),
        add_enum_btn,
        rename_enum_btn,
        remove_enum_btn,
        enum_names: Vec::new(),
        selected_enum: 0,
        values_label,
        values_grid,
        enum_values: Vec::new(),
        flag_names: Vec::new(),
        selected_enum_value: None,
        new_value_label_label,
        new_value_label_edit,
        new_value_id_label,
        new_value_id_edit,
        new_value_label: String::new(),
        new_value_id: String::new(),
        add_value_btn,
        remove_value_btn,
        flags_label,
        flags_list,
        selected_flag: None,
        flag_label,
        flag_edit,
        new_flag: String::new(),
        add_flag_btn,
        remove_flag_btn,
        attrs_label,
        attrs_grid,
        attr_names: Vec::new(),
        attr_name_label,
        attr_edit,
        attr_value_label,
        attr_value_edit,
        new_attr_name: String::new(),
        new_attr_value: String::new(),
        add_attr_btn,
        remove_attr_btn,
        layout_combo,
        layout_names: Vec::new(),
        selected_layout: 0,
        layout_summary,
        layout_encodings_summary,
        layout_header_field_count: 0,
        layout_grid,
        layout_rows: Vec::new(),
        selected_layout_item: None,
        layout_up_btn,
        layout_down_btn,
        layout_insert_btn,
        layout_remove_btn,
        layout_header_label,
        layout_magic_label,
        layout_header_magic_edit,
        layout_file_label,
        layout_file_edit,
        layout_split_label,
        layout_split_edit,
        layout_builds_label,
        layout_builds_checks,
        layout_header_add_btn,
        layout_header_remove_btn,
        layout_header_grid,
        sample_records,
        sample_images,
        sample_thumb_indices: std::collections::HashMap::new(),
        sample_record_rows: Vec::new(),
        sample_record: None,
        sample_layout_label,
        sample_layout_combo,
        sample_layout: 0,
        sample_hex,
        sample_fields_grid,
        sample_field_ranges: Vec::new(),
        sample_encoding: None,
        sample_error,
        sample_info,
        sample_highlight: None,
        sample_hex_width: 300,
        sample_hex_height: 200,
        schema_errors: Vec::new(),
        error_fields: Vec::new(),
        error_layouts: Vec::new(),
        error_groups: Vec::new(),
        dialog_form: None,
        pending: None,
        field_cell_errors: Vec::new(),
        add_field_dialog: None,
    };
    init_sample_records(ui, &mut state, project, thumbs);
    state
}

fn init_sample_records(
    ui: &mut Ui<Msg>,
    state: &mut SchemaDoc,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    let Some(schema) = project.schema(&state.table) else {
        return;
    };
    let entries = sample_entries(schema, project);
    for (key, record, name) in entries {
        let thumb = if schema.map.is_some() {
            None
        } else {
            record_icon(project, &state.table, &record)
        };
        let mut icon = 0;
        if let Some(thumb) = &thumb {
            if let Some(image) = thumbs.and_then(|service| service.request(thumb.clone())) {
                let index = state.sample_images.add(&image);
                state.sample_thumb_indices.insert(thumb.clone(), index);
                icon = index;
            } else if let Some(&index) = state.sample_thumb_indices.get(thumb) {
                icon = index;
            }
        }
        state.sample_record_rows.push(SampleRecordRow {
            key,
            name,
            thumb,
            icon,
        });
    }
    rebuild_sample_list(ui, state);
}

fn sample_entries(schema: &Schema, project: &Project) -> Vec<(Key, Record, String)> {
    if schema.map.is_some() && schema.table == "maps" {
        let mut keys: Vec<Key> = project.map_documents.keys().cloned().collect();
        keys.sort_by(|left, right| left.as_str().cmp(right.as_str()));
        return keys
            .into_iter()
            .filter_map(|key| {
                let map = project.map_documents.get(&key)?;
                let name = eostudio_core::map_model::map_name(map, schema).to_owned();
                let name = if name.trim().is_empty() {
                    key.to_string()
                } else {
                    name
                };
                Some((key, map.to_record(schema), name))
            })
            .collect();
    }
    sample_records(project, &schema.table)
        .into_iter()
        .map(|(key, record)| {
            let name = record_display_name(schema, &key, &record);
            (key, record, name)
        })
        .collect()
}

fn rebuild_sample_list(ui: &mut Ui<Msg>, state: &mut SchemaDoc) {
    ui[state.sample_records].set_images(state.sample_images.clone());
    let items: Vec<ListItem> = state
        .sample_record_rows
        .iter()
        .map(|row| ListItem::new(row.name.clone()).image(row.icon))
        .collect();
    ui[state.sample_records].set_items(items);
    let selected = state
        .sample_record
        .as_ref()
        .and_then(|key| {
            state
                .sample_record_rows
                .iter()
                .position(|row| &row.key == key)
        })
        .or_else(|| (!state.sample_record_rows.is_empty()).then_some(0));
    ui[state.sample_records].set_selected(selected);
    if state.sample_record.is_none() {
        state.sample_record =
            selected.and_then(|row| state.sample_record_rows.get(row).map(|row| row.key.clone()));
    }
}

pub(super) fn apply_sample_thumb(
    ui: &mut Ui<Msg>,
    state: &mut SchemaDoc,
    key: &ThumbKey,
    image: &Image,
) {
    if !state
        .sample_record_rows
        .iter()
        .any(|row| row.thumb.as_ref() == Some(key))
    {
        return;
    }
    let index = if let Some(index) = state.sample_thumb_indices.get(key).copied() {
        index
    } else {
        let index = state.sample_images.push(image.clone());
        state.sample_thumb_indices.insert(key.clone(), index);
        index
    };
    for row in &mut state.sample_record_rows {
        if row.thumb.as_ref() == Some(key) {
            row.icon = index;
        }
    }
    rebuild_sample_list(ui, state);
}

fn sample_records(project: &Project, table: &str) -> Vec<(Key, Record)> {
    if let Some(records) = project.tables.get(table) {
        let mut entries: Vec<(Key, Record)> = records
            .iter()
            .map(|(key, record)| (key.clone(), record.clone()))
            .collect();
        entries.sort_by(|left, right| left.0.as_str().cmp(right.0.as_str()));
        return entries;
    }
    let mut out = Vec::new();
    if let Some(by_owner) = project.attached.get(table) {
        for (owner, records) in by_owner {
            if let Some(record) = records.first() {
                out.push((owner.clone(), record.clone()));
            }
        }
    }
    out
}

fn record_display_name(schema: &Schema, key: &Key, record: &Record) -> String {
    if let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return name.clone();
    }
    key.to_string()
}

// ---------------------------------------------------------------------------
// Refresh
// ---------------------------------------------------------------------------

pub(super) fn refresh_all(
    ui: &mut Ui<Msg>,
    state: &mut SchemaDoc,
    schema: &Schema,
    project: &Project,
) {
    refresh_fields(ui, state, schema, project);
    refresh_metadata(ui, state, schema);
    refresh_groups(ui, state, schema);
    refresh_enums(ui, state, schema);
    refresh_layouts(ui, state, schema);
    refresh_sample(ui, state, schema, project);
    if let Some(layers_state) = state.layers.as_mut() {
        layers::refresh(ui, layers_state, schema, project);
    }
}

/// Updates only the schema description box after a description edit.
pub(super) fn refresh_description(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    refresh_description_edit(ui, state, schema);
}

/// Updates one field's grid row and its detail form after a metadata-only edit.
/// Returns whether the row's cell text changed, so the caller can refit columns.
pub(super) fn refresh_field(
    ui: &mut Ui<Msg>,
    state: &mut SchemaDoc,
    schema: &Schema,
    project: &Project,
    path: &SchemaFieldPath,
) -> Option<bool> {
    let row = state
        .field_rows
        .iter()
        .position(|meta| &meta.path == path)?;
    if state.field_stored.len() != state.field_rows.len() {
        return None;
    }
    let meta = state.field_rows[row].clone();
    let mut cells = field_row_cells(schema, project, &meta, &state.field_stored[row]);
    let mut error_cols: Vec<(usize, String)> = Vec::new();
    for error in &state.field_cell_errors {
        if error.path == *path && error.col < FIELD_COL_COUNT {
            cells[error.col] = error.text.clone();
            error_cols.push((error.col, error.reason.clone()));
        }
    }
    let mut row_changed = false;
    for (col, text) in cells.into_iter().enumerate() {
        if ui[state.fields_grid].cell(row, col) != text {
            ui[state.fields_grid].set_text(row, col, text);
            row_changed = true;
        }
        let error = error_cols.iter().find(|(error_col, _)| *error_col == col);
        ui[state.fields_grid].set_cell_hint(row, col, error.map(|(_, reason)| reason.clone()));
        ui[state.fields_grid].set_cell_color(
            row,
            col,
            error.map(|_| TextColor::Role(ColorRole::ErrorText)),
        );
    }
    refresh_selected_field_detail(ui, state, schema);
    // The stored-in marker is part of this row; metadata edits leave the
    // cached layout labels alone and only redraw the row above.
    Some(row_changed)
}

fn add_stored_path(
    storage: &mut std::collections::HashMap<String, Vec<String>>,
    path: &str,
    label: &str,
) {
    let labels = storage.entry(path.to_owned()).or_default();
    if !labels.iter().any(|seen| seen == label) {
        labels.push(label.to_owned());
    }
}

fn collect_field_paths(field: &Field, prefix: &str, out: &mut Vec<String>) {
    match &field.ty {
        FieldType::Struct(fields) => {
            for child in fields {
                let path = format!("{prefix}.{}", child.name);
                out.push(path.clone());
                collect_field_paths(child, &path, out);
            }
        }
        FieldType::List { item, .. } => {
            if let FieldType::Struct(fields) = item.as_ref() {
                for child in fields {
                    let path = format!("{prefix}.{}", child.name);
                    out.push(path.clone());
                    collect_field_paths(child, &path, out);
                }
            }
        }
        _ => {}
    }
}

fn named_encoding_plain(encoding: &eostudio_core::schema::Encoding) -> String {
    use eostudio_core::schema::{Encoding, TextLength};
    match encoding {
        Encoding::Text { length, transform } => {
            let shape = match length {
                TextLength::Fixed { length, pad } => {
                    if *pad == 0 {
                        format!("fixed text, {length} bytes")
                    } else {
                        format!("fixed text, {length} bytes, pad {pad}")
                    }
                }
                TextLength::Prefix { prefix, offset } => {
                    let prefix = match prefix {
                        eostudio_core::schema::LengthPrefix::Char => "1-byte length",
                        eostudio_core::schema::LengthPrefix::Short => "2-byte length",
                    };
                    if *offset == 0 {
                        format!("text, {prefix}")
                    } else if *offset > 0 {
                        format!("text, {prefix} +{offset}")
                    } else {
                        format!("text, {prefix} {offset}")
                    }
                }
            };
            let transform = match transform {
                eostudio_core::schema::TextTransform::EmfMapString => {
                    ", map text transform".to_owned()
                }
            };
            format!("{shape}{transform}")
        }
        other => layout_encoding_plain(other),
    }
}

fn field_row_cells(
    schema: &Schema,
    project: &Project,
    meta: &FieldRowMeta,
    stored: &str,
) -> Vec<String> {
    let Some(field) = locate_field(&schema.fields, meta.path.segments()) else {
        return vec![String::new(); FIELD_COL_COUNT];
    };
    let indent = if meta.depth == 0 {
        String::new()
    } else {
        format!("{} ", "·".repeat(meta.depth))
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
        stored.to_owned(),
    ]
}

fn refresh_fields(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema, project: &Project) {
    let mut rows = Vec::new();
    flatten_fields(&schema.fields, &[], 0, &mut rows);
    state.field_rows = rows;
    if let Some(selected) = &state.selected_field
        && !state.field_rows.iter().any(|meta| &meta.path == selected)
    {
        state.selected_field = None;
    }
    if state.selected_field.is_none() {
        state.selected_field = state.field_rows.first().map(|meta| meta.path.clone());
    }
    ui[state.fields_grid].set_columns(fields_columns(project, Some(schema)));
    // Flatten each layout once and index its bound field paths; the old code
    // repeated this scan for every field row.
    let mut storage_by_path: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    let document_fields = schema.document_fields();
    for (format, layout) in &schema.layouts {
        let fields_for_layout: &[Field] =
            if layout.kind == eostudio_core::schema::LayoutKind::Single {
                &document_fields
            } else {
                &schema.fields
            };
        let mut layout_rows = Vec::new();
        flatten_layout(&layout.items, fields_for_layout, &[], 0, &mut layout_rows);
        let label = stored_layout_label(format);
        for row in layout_rows {
            if let Some(path) = row.bound_field_path {
                add_stored_path(&mut storage_by_path, &path, &label);
            }
        }
        if layout.kind == eostudio_core::schema::LayoutKind::Single {
            for item in &layout.header.fields {
                if let Some(name) = &item.field {
                    let mut prefixes = vec![name.clone()];
                    if let Some(field) = schema.fields.iter().find(|field| &field.name == name) {
                        collect_field_paths(field, name, &mut prefixes);
                    }
                    for path in prefixes {
                        add_stored_path(&mut storage_by_path, &path, &label);
                    }
                }
            }
        }
    }
    state.field_stored = state
        .field_rows
        .iter()
        .map(|meta| {
            let path = meta.path.to_string();
            storage_by_path
                .get(&path)
                .filter(|labels| !labels.is_empty())
                .map(|labels| labels.join(", "))
                .unwrap_or_else(|| "Not exported".to_owned())
        })
        .collect();
    let mut cells: Vec<Vec<String>> = state
        .field_rows
        .iter()
        .enumerate()
        .map(|(row_index, meta)| {
            field_row_cells(schema, project, meta, &state.field_stored[row_index])
        })
        .collect();
    let overrides = state.field_cell_errors.clone();
    let mut error_hints: Vec<(usize, usize, String)> = Vec::new();
    for error in &overrides {
        if let Some(row) = state
            .field_rows
            .iter()
            .position(|meta| meta.path == error.path)
            && error.col < FIELD_COL_COUNT
        {
            if let Some(cell_row) = cells.get_mut(row) {
                cell_row[error.col] = error.text.clone();
            }
            error_hints.push((row, error.col, error.reason.clone()));
        }
    }
    ui[state.fields_grid].set_cells(cells);
    for (row, col, reason) in error_hints {
        ui[state.fields_grid].set_cell_color(row, col, Some(TextColor::Role(ColorRole::ErrorText)));
        ui[state.fields_grid].set_cell_hint(row, col, Some(reason));
    }
    let selected_row = state.selected_field.as_ref().and_then(|selected| {
        state
            .field_rows
            .iter()
            .position(|meta| &meta.path == selected)
    });
    ui[state.fields_grid].set_selected(selected_row.map(|row| (row, 0)));
    for row in 0..state.field_rows.len() {
        let meta = state.field_rows[row].clone();
        let first = meta
            .path
            .segments()
            .first()
            .map(String::as_str)
            .unwrap_or_default();
        if state
            .error_fields
            .iter()
            .any(|field| field == first || meta.path.to_string().starts_with(field))
        {
            for col in 0..FIELD_COL_COUNT {
                ui[state.fields_grid].set_cell_color(
                    row,
                    col,
                    Some(TextColor::Role(ColorRole::ErrorText)),
                );
            }
        }
    }

    refresh_selected_field_detail(ui, state, schema);
    refresh_cases(ui, state, schema);
    refresh_description_edit(ui, state, schema);
}

fn refresh_selected_field_detail(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    let selected_field = state.selected_field.clone();
    let field = selected_field
        .as_ref()
        .and_then(|path| locate_field(&schema.fields, path.segments()).cloned());
    if let Some(field) = &field {
        ui[state.detail_title].set_caption(format!(
            "{}  ({})",
            selected_field
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_else(|| field.name.clone()),
            field_type_display(schema, &field.ty)
        ));
        let help_value = field.hints.help.clone().unwrap_or_default();
        if ui[state.detail_help].text() != help_value && !ui.has_focus(state.detail_help) {
            ui[state.detail_help].set_text(help_value);
        }
        ui[state.detail_help].set_enabled(true);
        let values = [
            field.hints.unit.clone().unwrap_or_default(),
            field.hints.short_label.clone().unwrap_or_default(),
            field.hints.columns.join(", "),
            field
                .hints
                .applies
                .as_ref()
                .map(format_condition)
                .unwrap_or_default(),
            field.hints.tab.clone().unwrap_or_default(),
            field
                .hints
                .order
                .map(|order| order.to_string())
                .unwrap_or_default(),
            field.hints.labels.join(", "),
            format_default_toml(field.default.as_ref()),
        ];
        for (index, value) in values.into_iter().enumerate() {
            let edit = state.detail_edits[index];
            if ui[edit].text() != value && !ui.has_focus(edit) {
                ui[edit].set_text(value.clone());
                ui[edit].set_selection(0, 0);
            }
            ui[edit].set_hint(value);
            ui[edit].set_enabled(true);
        }
        ui[state.detail_title].set_enabled(true);
    } else {
        ui[state.detail_title].set_caption("Select a field");
        if !ui[state.detail_help].text().is_empty() && !ui.has_focus(state.detail_help) {
            ui[state.detail_help].set_text("");
        }
        ui[state.detail_help].set_enabled(false);
        for edit in state.detail_edits {
            if !ui[edit].text().is_empty() && !ui.has_focus(edit) {
                ui[edit].set_text("");
            }
            ui[edit].set_hint("");
            ui[edit].set_enabled(false);
        }
        ui[state.detail_title].set_enabled(false);
    }
    for label in state.detail_labels {
        ui[label].set_enabled(field.is_some());
    }
    ui[state.remove_field_btn].set_enabled(field.is_some());
}

fn refresh_cases(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    let selected_field = state.selected_field.clone();
    let field = selected_field
        .as_ref()
        .and_then(|path| locate_field(&schema.fields, path.segments()).cloned());
    let cases = field
        .as_ref()
        .map(|field| field.hints.cases.clone())
        .unwrap_or_default();
    state.cases = cases.clone();
    let case_cells: Vec<Vec<String>> = cases
        .iter()
        .map(|case| {
            vec![
                format_condition(&case.when),
                case.label.clone().unwrap_or_default(),
                case.help.clone().unwrap_or_default(),
                case.unit.clone().unwrap_or_default(),
                format_ref(case.reference.as_ref()),
                case.widget.clone().unwrap_or_default(),
                case.labels.join(", "),
                case.roles
                    .as_ref()
                    .map(|roles| format_roles(roles))
                    .unwrap_or_default(),
                case.min
                    .map(crate::editor::record::format_range_bound)
                    .unwrap_or_default(),
                case.max
                    .map(crate::editor::record::format_range_bound)
                    .unwrap_or_default(),
            ]
        })
        .collect();
    ui[state.cases_grid].set_cells(case_cells);
    if let Some(row) = state.selected_case.filter(|row| *row < cases.len()) {
        ui[state.cases_grid].set_selected(Some((row, 0)));
    } else {
        state.selected_case = None;
        ui[state.cases_grid].set_selected(None);
    }
    ui[state.cases_label].set_caption(format!(
        "Cases of {} ({})",
        field.as_ref().map(|f| f.name.as_str()).unwrap_or("—"),
        cases.len()
    ));
    ui[state.add_case_btn].set_enabled(field.is_some());
    ui[state.remove_case_btn].set_enabled(field.is_some() && state.selected_case.is_some());
}

fn refresh_metadata(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    let label_text = schema.label.clone().unwrap_or_default();
    if ui[state.label_edit].text() != label_text && !ui.has_focus(state.label_edit) {
        ui[state.label_edit].set_text(label_text);
        ui[state.label_edit].set_selection(0, 0);
    }
    ui[state.label_edit].set_enabled(true);
    let singular_text = schema.singular.clone().unwrap_or_default();
    if ui[state.singular_edit].text() != singular_text && !ui.has_focus(state.singular_edit) {
        ui[state.singular_edit].set_text(singular_text);
        ui[state.singular_edit].set_selection(0, 0);
    }
    ui[state.singular_edit].set_enabled(true);
    if let Some(icon) = schema.icon.as_deref()
        && let Some(name) = eostudio_core::schema::ICON_NAMES
            .iter()
            .copied()
            .find(|name| *name == icon)
        && !state.icon_names.contains(&name)
    {
        state.icon_names.push(name);
        state
            .icon_names
            .sort_by_key(|name| crate::dialogs::record_type::icon_display_label(name));
    }
    let mut items = vec!["(App default)".to_owned()];
    items.extend(
        state
            .icon_names
            .iter()
            .map(|name| crate::dialogs::record_type::icon_display_label(name)),
    );
    let images = std::iter::once(None)
        .chain(crate::dialogs::record_type::icon_images(&state.icon_names))
        .collect::<Vec<_>>();
    let selected = schema
        .icon
        .as_deref()
        .and_then(|icon| state.icon_names.iter().position(|name| *name == icon))
        .map(|index| index + 1)
        .unwrap_or(0);
    set_combo(ui, state.icon_combo, &items, selected);
    ui[state.icon_combo].set_row_images(images);
    ui[state.icon_combo].set_enabled(true);
}

fn refresh_description_edit(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    let description = schema.description.clone().unwrap_or_default();
    if ui[state.description_edit].text() != description && !ui.has_focus(state.description_edit) {
        ui[state.description_edit].set_text(description);
        ui[state.description_edit].set_selection(0, 0);
    }
    ui[state.description_edit].set_enabled(true);
}

fn refresh_groups(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    state.group_names = schema.groups.keys().cloned().collect();
    let cells: Vec<Vec<String>> = state
        .group_names
        .iter()
        .map(|name| {
            let hints = schema.group(name).cloned().unwrap_or_default();
            vec![
                name.clone(),
                hints.help.unwrap_or_default(),
                hints
                    .applies
                    .as_ref()
                    .map(format_condition)
                    .unwrap_or_default(),
                hints.detail_label.unwrap_or_default(),
                hints.detail_help.unwrap_or_default(),
            ]
        })
        .collect();
    ui[state.groups_grid].set_cells(cells);
    for (row, name) in state.group_names.iter().enumerate() {
        if state.error_groups.iter().any(|group| group == name) {
            for col in 0..5 {
                ui[state.groups_grid].set_cell_color(
                    row,
                    col,
                    Some(TextColor::Role(ColorRole::ErrorText)),
                );
            }
        }
    }
}

fn count_phrase(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn set_combo(ui: &mut Ui<Msg>, combo: Handle<ComboBox<Msg>>, items: &[String], selected: usize) {
    ui[combo].set_items(items.iter().cloned());
    if items.is_empty() {
        ui[combo].set_selected(None);
    } else {
        ui[combo].set_selected(Some(selected.min(items.len() - 1)));
    }
}

fn refresh_enums(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    state.enum_names = schema.enums.keys().cloned().collect();
    if state.selected_enum >= state.enum_names.len() {
        state.selected_enum = state.enum_names.len().saturating_sub(1);
    }
    let tile_enum = state
        .is_map_schema
        .then(|| {
            schema.map.as_ref().and_then(|map| {
                map.grid_layers
                    .iter()
                    .find(|layer| layer.role.as_deref() == Some("spec"))
                    .or_else(|| map.grid_layers.first())
                    .map(|layer| layer.enum_name.clone())
            })
        })
        .flatten();
    let tile_link = tile_enum.as_deref().is_some_and(|tile_enum| {
        state
            .enum_names
            .get(state.selected_enum)
            .is_some_and(|name| name == tile_enum)
    });
    state.enum_tile_link_visible = tile_link;
    ui[state.enum_layers_link].set_visible(tile_link);
    set_combo(ui, state.enum_combo, &state.enum_names, state.selected_enum);
    let enum_def = state.selected_enum_def(schema).cloned();
    if enum_def.is_some() {
        let name = state
            .enum_names
            .get(state.selected_enum)
            .cloned()
            .unwrap_or_default();
        if ui[state.enum_name_edit].text() != name && !ui.has_focus(state.enum_name_edit) {
            ui[state.enum_name_edit].set_text(name);
        }
        state.enum_name_text = state
            .enum_names
            .get(state.selected_enum)
            .cloned()
            .unwrap_or_default();
    } else {
        if !ui[state.enum_name_edit].text().is_empty() && !ui.has_focus(state.enum_name_edit) {
            ui[state.enum_name_edit].set_text("");
        }
        state.enum_name_text.clear();
    }
    state.enum_values = enum_def
        .as_ref()
        .map(|def| {
            def.values
                .iter()
                .map(|(label, value)| (label.clone(), *value))
                .collect()
        })
        .unwrap_or_default();
    state.flag_names = enum_def
        .as_ref()
        .map(|def| def.flags.keys().cloned().collect())
        .unwrap_or_default();
    if let Some(selected) = &state.selected_flag
        && !state.flag_names.contains(selected)
    {
        state.selected_flag = None;
    }
    if state.selected_flag.is_none() {
        state.selected_flag = state.flag_names.first().cloned();
    }
    ui[state.flags_list].set_items(state.flag_names.iter().cloned());
    let flag_row = state
        .selected_flag
        .as_ref()
        .and_then(|selected| state.flag_names.iter().position(|flag| flag == selected));
    ui[state.flags_list].set_selected(flag_row);
    ui[state.flags_label].set_caption(format!("Flags ({})", state.flag_names.len()));
    if let Some(selected) = &state.selected_enum_value
        && !state.enum_values.iter().any(|(label, _)| label == selected)
    {
        state.selected_enum_value = None;
    }
    if state.selected_enum_value.is_none() {
        state.selected_enum_value = state.enum_values.first().map(|(label, _)| label.clone());
    }
    let mut columns = vec![
        GridColumn::new("Value").with_width(130),
        GridColumn::new("Number").with_width(70),
    ];
    for flag in &state.flag_names {
        columns.push(GridColumn::new(flag.clone()).with_width(78).check());
    }
    columns.push(GridColumn::new("Attributes").with_width(190).read_only());
    ui[state.values_grid].set_columns(columns);
    let cells: Vec<Vec<String>> = state
        .enum_values
        .iter()
        .map(|(label, value)| {
            let mut row = vec![label.clone(), value.to_string()];
            let def = enum_def.as_ref();
            for flag in &state.flag_names {
                let checked = def.is_some_and(|def| def.has_flag(label, flag));
                row.push(checked.to_string());
            }
            let attrs = def
                .and_then(|def| def.variant_attrs(label))
                .map(|attrs| {
                    attrs
                        .iter()
                        .map(|(name, value)| format!("{name}={}", format_attr_value(value)))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            row.push(attrs);
            row
        })
        .collect();
    ui[state.values_grid].set_cells(cells);
    let selected_row = state.selected_enum_value.as_ref().and_then(|selected| {
        state
            .enum_values
            .iter()
            .position(|(label, _)| label == selected)
    });
    ui[state.values_grid].set_selected(selected_row.map(|row| (row, 0)));
    if let Some(row) = selected_row {
        ui[state.values_grid].ensure_visible((row, 0));
    }
    ui[state.values_label].set_caption(format!(
        "Values of {} ({})",
        state
            .enum_names
            .get(state.selected_enum)
            .map(String::as_str)
            .unwrap_or("—"),
        state.enum_values.len()
    ));

    let attrs: Vec<(String, String)> = enum_def
        .as_ref()
        .and_then(|def| {
            let label = state.selected_enum_value.as_deref()?;
            def.variant_attrs(label)
        })
        .map(|attrs| {
            attrs
                .iter()
                .map(|(name, value)| (name.clone(), format_attr_value(value)))
                .collect()
        })
        .unwrap_or_default();
    state.attr_names = attrs.iter().map(|(name, _)| name.clone()).collect();
    ui[state.attrs_grid].set_cells(
        attrs
            .iter()
            .map(|(name, value)| vec![name.clone(), value.clone()])
            .collect::<Vec<_>>(),
    );
    ui[state.attrs_label].set_caption(match &state.selected_enum_value {
        Some(label) => format!("Attributes of {label} ({})", attrs.len()),
        None => "Attributes".to_owned(),
    });
    let has_enum = enum_def.is_some();
    ui[state.add_value_btn].set_enabled(has_enum);
    ui[state.remove_value_btn].set_enabled(has_enum && state.selected_enum_value.is_some());
    ui[state.add_flag_btn].set_enabled(has_enum);
    ui[state.remove_flag_btn].set_enabled(has_enum && state.selected_flag.is_some());
    ui[state.add_attr_btn].set_enabled(has_enum && state.selected_enum_value.is_some());
    ui[state.remove_attr_btn].set_enabled(has_enum && state.selected_enum_value.is_some());
}

fn refresh_layouts(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    state.layout_names = schema.layouts.keys().cloned().collect();
    if state.selected_layout >= state.layout_names.len() {
        state.selected_layout = state.layout_names.len().saturating_sub(1);
    }
    if state.sample_layout >= state.layout_names.len() {
        state.sample_layout = state.layout_names.len().saturating_sub(1);
    }
    let layout_labels: Vec<String> = state
        .layout_names
        .iter()
        .map(|name| crate::display::layout_display_label(name))
        .collect();
    set_combo(
        ui,
        state.layout_combo,
        &layout_labels,
        state.selected_layout,
    );
    set_combo(
        ui,
        state.sample_layout_combo,
        &layout_labels,
        state.sample_layout,
    );
    let format = state.selected_layout_name().map(str::to_owned);
    let Some(layout) = format.as_deref().and_then(|format| schema.layout(format)) else {
        state.layout_rows.clear();
        state.layout_header_field_count = 0;
        ui[state.layout_grid].set_cells(Vec::<Vec<String>>::new());
        ui[state.layout_summary].set_caption("No layouts");
        ui[state.layout_encodings_summary].set_caption("");
        if !ui[state.layout_header_magic_edit].text().is_empty()
            && !ui.has_focus(state.layout_header_magic_edit)
        {
            ui[state.layout_header_magic_edit].set_text("");
        }
        let show_file_settings = !state.is_map_schema;
        for handle in [
            state.layout_file_label,
            state.layout_split_label,
            state.layout_builds_label,
        ] {
            ui[handle].set_visible(show_file_settings);
        }
        for handle in [state.layout_file_edit, state.layout_split_edit] {
            ui[handle].set_visible(show_file_settings);
            if !ui[handle].text().is_empty() && !ui.has_focus(handle) {
                ui[handle].set_text("");
            }
            ui[handle].set_enabled(false);
        }
        for handle in state.layout_builds_checks {
            ui[handle].set_visible(show_file_settings);
            ui[handle].set_checked(false);
            ui[handle].set_enabled(false);
        }
        ui[state.layout_header_grid].set_cells(Vec::<Vec<String>>::new());
        ui[state.layout_header_add_btn].set_enabled(false);
        ui[state.layout_header_remove_btn].set_enabled(false);
        return;
    };
    let magic = layout.header.magic.clone().unwrap_or_default();
    if ui[state.layout_header_magic_edit].text() != magic
        && !ui.has_focus(state.layout_header_magic_edit)
    {
        ui[state.layout_header_magic_edit].set_text(magic);
        ui[state.layout_header_magic_edit].set_selection(0, 0);
    }
    let document_fields = schema.document_fields();
    let bound_fields: &[Field] = if layout.kind == eostudio_core::schema::LayoutKind::Single {
        &document_fields
    } else {
        &schema.fields
    };
    let show_file_settings = !state.is_map_schema;
    for handle in [
        state.layout_file_label,
        state.layout_split_label,
        state.layout_builds_label,
    ] {
        ui[handle].set_visible(show_file_settings);
    }
    for handle in [state.layout_file_edit, state.layout_split_edit] {
        ui[handle].set_visible(show_file_settings);
    }
    for handle in state.layout_builds_checks {
        ui[handle].set_visible(show_file_settings);
    }
    let entry = eostudio_core::schema::file_entry_for_layout(
        schema,
        &format.clone().unwrap_or_default(),
        layout,
    );
    let file_text = layout
        .file
        .clone()
        .or_else(|| entry.as_ref().map(|entry| entry.file.clone()))
        .unwrap_or_default();
    if ui[state.layout_file_edit].text() != file_text && !ui.has_focus(state.layout_file_edit) {
        ui[state.layout_file_edit].set_text(file_text);
        ui[state.layout_file_edit].set_selection(0, 0);
    }
    let split_text = layout
        .split
        .or_else(|| entry.as_ref().and_then(|entry| entry.split))
        .map(|split| split.to_string())
        .unwrap_or_default();
    if ui[state.layout_split_edit].text() != split_text && !ui.has_focus(state.layout_split_edit) {
        ui[state.layout_split_edit].set_text(split_text);
        ui[state.layout_split_edit].set_selection(0, 0);
    }
    let builds = if let Some(format) = format.as_deref() {
        eostudio_core::schema::resolved_builds(schema, format, layout)
    } else {
        Vec::new()
    };
    for (index, handle) in state.layout_builds_checks.into_iter().enumerate() {
        ui[handle].set_checked(builds.contains(&BuildKind::ALL[index]));
        ui[handle].set_enabled(show_file_settings);
    }
    ui[state.layout_file_edit].set_enabled(show_file_settings);
    ui[state.layout_split_edit].set_enabled(show_file_settings);
    let mut header_cells: Vec<Vec<String>> = layout
        .header
        .fields
        .iter()
        .map(|item| {
            let field = item
                .field
                .as_deref()
                .and_then(|name| bound_fields.iter().find(|field| field.name == name));
            let name = field
                .map(crate::display::field_label)
                .or_else(|| item.field.clone())
                .unwrap_or_default();
            vec![
                "Header field".to_owned(),
                layout_encoding_plain(&item.encoding),
                name,
            ]
        })
        .collect();
    state.layout_header_field_count = header_cells.len();
    header_cells.extend(layout.header.items.iter().map(|item| {
        vec![
            header_role_plain(item.role).to_owned(),
            scalar_encoding_plain(item.encoding),
            item.name.clone().unwrap_or_default(),
        ]
    }));
    ui[state.layout_header_grid].set_cells(header_cells);
    ui[state.layout_header_add_btn].set_enabled(true);
    ui[state.layout_header_remove_btn].set_enabled(!layout.header.items.is_empty());
    let mut rows = Vec::new();
    flatten_layout(&layout.items, bound_fields, &[], 0, &mut rows);
    state.layout_rows = rows;
    if let Some(selected) = &state.selected_layout_item
        && !state.layout_rows.iter().any(|meta| &meta.path == selected)
    {
        state.selected_layout_item = None;
    }
    let cells: Vec<Vec<String>> = state
        .layout_rows
        .iter()
        .map(|meta| {
            let indent = if meta.depth == 0 {
                String::new()
            } else {
                format!("{} ", "·".repeat(meta.depth))
            };
            let name = meta
                .field
                .clone()
                .or_else(|| meta.length.clone())
                .unwrap_or_else(|| {
                    if meta.raw {
                        "(reserved)".to_owned()
                    } else {
                        "(element)".to_owned()
                    }
                });
            let field = meta
                .field
                .as_deref()
                .filter(|field| *field != name)
                .unwrap_or_default()
                .to_owned();
            vec![
                format!("{indent}{name}"),
                field,
                meta.encoding.clone(),
                meta.length_count.clone(),
                meta.reserved.to_string(),
            ]
        })
        .collect();
    ui[state.layout_grid].set_cells(cells);
    for (row, meta) in state.layout_rows.iter().enumerate() {
        ui[state.layout_grid].set_cell_hint(
            row,
            super::LAYOUT_COL_ENCODING,
            Some(meta.encoding_syntax.clone()),
        );
    }
    let selected_row = state.selected_layout_item.as_ref().and_then(|selected| {
        state
            .layout_rows
            .iter()
            .position(|meta| &meta.path == selected)
    });
    ui[state.layout_grid].set_selected(selected_row.map(|row| (row, 0)));
    if let Some(row) = selected_row {
        ui[state.layout_grid].ensure_visible((row, 0));
    }
    for row in 0..state.layout_rows.len() {
        let meta = state.layout_rows[row].clone();
        let marked = state.error_layouts.iter().any(|(error_format, prefix)| {
            error_format == format.as_deref().unwrap_or_default()
                && (prefix.is_empty()
                    || meta.path.starts_with(prefix.as_slice())
                    || prefix.first() == meta.path.first())
        });
        if marked {
            for col in 0..4 {
                ui[state.layout_grid].set_cell_color(
                    row,
                    col,
                    Some(TextColor::Role(ColorRole::ErrorText)),
                );
            }
        }
    }
    let entries = count_phrase(layout.items.len(), "layout entry", "layout entries");
    let header_rows = layout.header.fields.len() + layout.header.items.len();
    let header_entries = count_phrase(header_rows, "header entry", "header entries");
    ui[state.layout_summary].set_caption(format!("{entries} · {header_entries}"));
    if layout.encodings.is_empty() {
        ui[state.layout_encodings_summary].set_caption("");
    } else {
        let parts: Vec<String> = layout
            .encodings
            .iter()
            .map(|(name, named)| {
                let plain = name.replace('_', " ");
                let plain = plain
                    .chars()
                    .enumerate()
                    .map(|(index, ch)| {
                        if index == 0 {
                            ch.to_uppercase().collect::<String>()
                        } else {
                            ch.to_string()
                        }
                    })
                    .collect::<String>();
                format!("{plain}: {}", named_encoding_plain(&named.encoding))
            })
            .collect();
        ui[state.layout_encodings_summary]
            .set_caption(format!("Named encodings — {}", parts.join("; ")));
    }
    let has_selected = state.selected_layout_item.is_some();
    ui[state.layout_up_btn].set_enabled(has_selected);
    ui[state.layout_down_btn].set_enabled(has_selected);
    ui[state.layout_remove_btn].set_enabled(has_selected);
    ui[state.layout_insert_btn].set_enabled(!layout.items.is_empty() || !schema.fields.is_empty());
}

fn refresh_sample(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema, project: &Project) {
    if state.sample_record_rows.is_empty() {
        for (key, record, name) in sample_entries(schema, project) {
            let thumb = if schema.map.is_some() {
                None
            } else {
                record_icon(project, &state.table, &record)
            };
            state.sample_record_rows.push(SampleRecordRow {
                key,
                name,
                thumb,
                icon: 0,
            });
        }
        rebuild_sample_list(ui, state);
    }
    if let Some(selected) = &state.sample_record
        && !state
            .sample_record_rows
            .iter()
            .any(|row| &row.key == selected)
    {
        state.sample_record = None;
    }
    if state.sample_record.is_none() {
        state.sample_record = state.sample_record_rows.first().map(|row| row.key.clone());
        if let Some(row) = state.sample_record.as_ref().and_then(|key| {
            state
                .sample_record_rows
                .iter()
                .position(|row| &row.key == key)
        }) {
            ui[state.sample_records].set_selected(Some(row));
        }
    }
    let layout = state.sample_layout_name().map(str::to_owned);
    let record = state.sample_record.as_ref().and_then(|key| {
        if schema.map.is_some() && schema.table == "maps" {
            let lookup = |table: &str, key: &Key| {
                project
                    .lock
                    .table(table)
                    .and_then(|lock| lock.id_of(key))
                    .or(Some(1))
            };
            let map = project.map_documents.get(key)?;
            let numeric = map.refs_to_ids(schema, &lookup).ok()?;
            return Some((key.clone(), numeric.to_record(schema)));
        }
        if let Some(records) = project.tables.get(&state.table) {
            records
                .get(key)
                .cloned()
                .map(|record| (key.clone(), record))
        } else {
            project.attached.get(&state.table).and_then(|by_owner| {
                by_owner
                    .get(key)
                    .and_then(|records| records.first().cloned())
                    .map(|record| (key.clone(), record))
            })
        }
    });
    let encoded = match (layout.as_deref(), &record) {
        (Some(layout), Some((_, record))) => {
            if schema.map.is_some() && schema.table == "maps" {
                encode_sample(schema, layout, record).map_err(|error| error.to_string())
            } else {
                let record_with_ids = refs_to_ids(record, schema, &|table, key| {
                    project
                        .lock
                        .table(table)
                        .and_then(|lock| lock.id_of(key))
                        .or(Some(1))
                });
                match record_with_ids {
                    Ok(record_with_ids) => encode_sample(schema, layout, &record_with_ids)
                        .map_err(|error| error.to_string()),
                    Err(error) => Err(error.to_string()),
                }
            }
        }
        (None, _) => Err("No layout defined".to_owned()),
        (_, None) => Err("No record to sample".to_owned()),
    };
    match encoded {
        Ok(sample) => {
            state.sample_encoding = Some(sample.clone());
            state.sample_field_ranges = sample.fields.clone();
            let record_name = record
                .as_ref()
                .map(|(key, record)| record_display_name(schema, key, record))
                .unwrap_or_default();
            ui[state.sample_info].set_caption(format!(
                "{} · {} · {} bytes",
                layout.as_deref().unwrap_or(""),
                record_name,
                sample.bytes.len()
            ));
            ui[state.sample_error].set_visible(false);
            let cells: Vec<Vec<String>> = sample
                .fields
                .iter()
                .map(|range| {
                    let hex = sample
                        .bytes
                        .get(range.range.start..range.range.end)
                        .map(|bytes| {
                            bytes
                                .iter()
                                .take(8)
                                .map(|byte| format!("{byte:02X}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default();
                    vec![
                        range.path.clone(),
                        format!("{}..{}", range.range.start, range.range.end),
                        hex,
                    ]
                })
                .collect();
            ui[state.sample_fields_grid].set_cells(cells);
            let selected_field = state.selected_field.as_ref().map(ToString::to_string);
            let selected_row = selected_field
                .as_ref()
                .and_then(|path| sample.fields.iter().position(|range| &range.path == path));
            ui[state.sample_fields_grid].set_selected(selected_row.map(|row| (row, 0)));
        }
        Err(error) => {
            state.sample_encoding = None;
            state.sample_field_ranges.clear();
            state.sample_highlight = None;
            ui[state.sample_info].set_caption(layout.unwrap_or_else(|| "No layout".to_owned()));
            ui[state.sample_error].set_caption(error);
            ui[state.sample_error].set_visible(true);
            ui[state.sample_fields_grid].set_cells(Vec::<Vec<String>>::new());
        }
    }
    state.sample_highlight = state.highlight_range();
    draw_hex(ui, state);
}

fn draw_hex(ui: &mut Ui<Msg>, state: &SchemaDoc) {
    let bytes = state
        .sample_encoding
        .as_ref()
        .map(|sample| sample.bytes.clone())
        .unwrap_or_default();
    let highlight = state.sample_highlight.clone();
    let width = state.sample_hex_width.max(160);
    let height = state.sample_hex_height.max(80);
    let colors = AppColors::from_scheme(ui.scheme());
    ui[state.sample_hex].set_color(Some(colors.surface));
    ui[state.sample_hex].draw(move |d| {
        let background = colors.surface;
        let frame = colors.chip_border;
        let muted = colors.code_comment;
        let ink = colors.node_title;
        let marked_bg = colors.chosen_background;
        let marked_ink = colors.chosen_text;
        d.fill_rect(Rect::new(0, 0, width, height), background);
        d.frame_rect(Rect::new(0, 0, width, height), frame);
        if bytes.is_empty() {
            d.text(Point::new(8, 8), "(no encoded bytes)", muted);
            return;
        }
        let left = 8;
        let offset_w = 40;
        let cell_w = 24;
        let line_h = 18;
        let per_line = (((width - left - offset_w - 8) / cell_w).clamp(4, 16)) as usize;
        let max_rows = ((height - 10) / line_h).max(1) as usize;
        for (row, chunk) in bytes.chunks(per_line).enumerate() {
            if row >= max_rows {
                d.text(
                    Point::new(left, 6 + row as i32 * line_h),
                    format!("… {} more bytes", bytes.len() - row * per_line),
                    muted,
                );
                break;
            }
            let y = 6 + row as i32 * line_h;
            let offset = row * per_line;
            d.text(Point::new(left, y), format!("{offset:04X}"), muted);
            for (index_in_row, byte) in chunk.iter().enumerate() {
                let index = offset + index_in_row;
                let x = left + offset_w + index_in_row as i32 * cell_w;
                let in_range = highlight
                    .as_ref()
                    .is_some_and(|range| range.contains(&index));
                if in_range {
                    d.fill_rect(Rect::new(x - 2, y - 1, cell_w - 2, line_h - 4), marked_bg);
                }
                let color = if in_range { marked_ink } else { ink };
                d.text(Point::new(x, y), format!("{byte:02X}"), color);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

pub(super) fn layout_schema_doc(ui: &mut Ui<Msg>, state: &mut SchemaDoc, width: i32, height: i32) {
    let tab_size = |ui: &Ui<Msg>, tab: usize| -> (i32, i32) {
        if let Some(rect) = ui.widget_rect(state.tab_scroll(tab)) {
            (rect.width - 4, rect.height - 4)
        } else {
            ((width - 12).max(240), (height - 34).max(180))
        }
    };
    let sizes = [
        tab_size(ui, TAB_FIELDS),
        tab_size(ui, TAB_GROUPS),
        tab_size(ui, TAB_ENUMS),
        tab_size(ui, TAB_LAYOUTS),
        tab_size(ui, TAB_SAMPLE),
    ];
    layout_fields(ui, state, sizes[TAB_FIELDS].0, sizes[TAB_FIELDS].1);
    layout_groups(ui, state, sizes[TAB_GROUPS].0, sizes[TAB_GROUPS].1);
    layout_enums(ui, state, sizes[TAB_ENUMS].0, sizes[TAB_ENUMS].1);
    layout_layouts(ui, state, sizes[TAB_LAYOUTS].0, sizes[TAB_LAYOUTS].1);
    layout_sample(ui, state, sizes[TAB_SAMPLE].0, sizes[TAB_SAMPLE].1);
    if let Some(layers_state) = state.layers.as_ref() {
        let scroll = state.scrolls.get(1).copied();
        let (w, h) = scroll
            .and_then(|scroll| ui.widget_rect(scroll))
            .map(|rect| (rect.width - 4, rect.height - 4))
            .unwrap_or(((width - 12).max(240), (height - 34).max(180)));
        layers::layout(ui, layers_state, w, h);
    }
}

macro_rules! set_bounds {
    ($ui:expr, $handle:expr, $x:expr, $y:expr, $w:expr, $h:expr $(,)?) => {
        $ui[$handle].set_bounds($x, $y, ($w).max(1), ($h).max(1));
    };
}

fn layout_fields(ui: &mut Ui<Msg>, state: &mut SchemaDoc, content_w: i32, h: i32) {
    let margin = 8;
    let full_w = (content_w - margin * 2).max(240);
    set_bounds!(ui, state.add_field_btn, margin, 4, 88, 22);
    set_bounds!(ui, state.remove_field_btn, margin + 92, 4, 78, 22);
    set_bounds!(ui, state.description_label, margin + 178, 8, 72, 14);
    set_bounds!(
        ui,
        state.description_edit,
        margin + 252,
        5,
        (full_w - 252).max(80),
        21,
    );
    let meta_y = 29;
    let label_w = 74;
    let singular_w = 126;
    let icon_label_w = 32;
    let icon_w = (full_w - label_w - 8 - singular_w - 8 - icon_label_w - 4).clamp(100, 220);
    set_bounds!(ui, state.label_label, margin, meta_y + 3, label_w, 14);
    set_bounds!(ui, state.label_edit, margin + label_w + 4, meta_y, 140, 21);
    let singular_x = margin + label_w + 4 + 140 + 10;
    set_bounds!(
        ui,
        state.singular_label,
        singular_x,
        meta_y + 3,
        label_w,
        14
    );
    set_bounds!(
        ui,
        state.singular_edit,
        singular_x + label_w + 4,
        meta_y,
        singular_w,
        21,
    );
    let icon_x = singular_x + label_w + 4 + singular_w + 10;
    set_bounds!(ui, state.icon_label, icon_x, meta_y + 3, icon_label_w, 14);
    set_bounds!(
        ui,
        state.icon_combo,
        icon_x + icon_label_w + 4,
        meta_y,
        icon_w,
        21,
    );
    let grid_y = 56;
    let wide = content_w >= 900;
    let (grid_w, grid_h, detail_x, detail_y, detail_w, detail_h) = if wide {
        let desired_detail_w = (content_w * 36 / 100).clamp(340, 600);
        let grid_w = (content_w - margin * 3 - desired_detail_w).max(360);
        let grid_h = (h - grid_y - 8).max(240);
        (
            grid_w,
            grid_h,
            margin * 2 + grid_w,
            grid_y,
            desired_detail_w,
            grid_h,
        )
    } else {
        let available = (h - grid_y - 4).max(120);
        let min_grid_h = 218.min((available - 64).max(96));
        let grid_h = (available - 126 - 6)
            .max(min_grid_h)
            .min((available - 56).max(60));
        let detail_y = grid_y + grid_h + 6;
        (
            full_w,
            grid_h,
            margin,
            detail_y,
            full_w,
            (h - detail_y - 4).max(40),
        )
    };
    set_bounds!(ui, state.fields_grid, margin, grid_y, grid_w, grid_h);
    fit_schema_grid_columns(ui, state.fields_grid, grid_w, grid_h, FIELD_COL_LABEL);
    set_bounds!(
        ui,
        state.detail_scroll,
        detail_x,
        detail_y,
        detail_w,
        detail_h
    );
    // Reserve the scrollbar strip so the details never get a horizontal scrollbar.
    let detail_inner_w = (detail_w - 20).max(160);
    layout_detail(ui, state, 0, 0, detail_inner_w);
    if let Some(row) = state.selected_field.as_ref().and_then(|selected| {
        state
            .field_rows
            .iter()
            .position(|meta| &meta.path == selected)
    }) {
        ui[state.fields_grid].ensure_visible((row, 0));
    }
}

/// Sizes a schema grid's columns to their headers and cell text. When the
/// natural widths fit, the flexible column takes the spare width; when they do
/// not, columns shrink toward their header widths so all headers stay visible
/// without horizontal scrolling. Only if even the headers cannot fit does the
/// grid scroll.
fn shrink_columns(minimum: &[i32], usable: i32) -> Vec<i32> {
    let count = minimum.len();
    if count == 0 {
        return Vec::new();
    }
    let total: i64 = minimum.iter().map(|width| i64::from(*width)).sum();
    if total <= 0 || usable <= 0 {
        return vec![1; count];
    }
    let usable = usable.max(count as i32);
    let mut widths = Vec::with_capacity(count);
    let mut assigned = 0i32;
    for (col, width) in minimum.iter().enumerate() {
        if col + 1 == count {
            widths.push((usable - assigned).max(1));
        } else {
            let scaled = (i64::from(*width) * i64::from(usable) / total).max(1) as i32;
            let scaled = scaled
                .min(usable - assigned - (count - col - 1) as i32)
                .max(1);
            widths.push(scaled);
            assigned += scaled;
        }
    }
    widths
}

pub(super) fn fit_schema_grid_columns(
    ui: &mut Ui<Msg>,
    grid: Handle<Grid<Msg>>,
    grid_w: i32,
    grid_h: i32,
    flex_col: usize,
) {
    let count = ui[grid].columns().len();
    if count == 0 || flex_col >= count {
        return;
    }
    let rows = ui[grid].rows();
    let row_height = ui[grid].row_height(0).max(1);
    let mut natural = vec![0i32; count];
    let mut minimum = vec![0i32; count];
    for (col, natural_width) in natural.iter_mut().enumerate() {
        let caption = ui[grid].columns()[col].caption().to_owned();
        let header_width = ui.text_size(&caption, false).width + 14;
        minimum[col] = header_width.max(36);
        let mut cell_width = header_width;
        let mut image_width = 0;
        for row in 0..rows {
            if let Some(image) = ui[grid].cell_image(row, col) {
                image_width = image_width.max(image.width() as i32);
            }
            let text = ui[grid].cell(row, col);
            if text.is_empty() {
                continue;
            }
            cell_width = cell_width.max(ui.text_size(&text, false).width + 10);
        }
        if image_width > 0 {
            let needed = image_width + 16;
            cell_width = cell_width.max(needed);
            minimum[col] = minimum[col].max(needed);
        }
        *natural_width = cell_width.clamp(minimum[col], 520);
    }
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let inner_h = (grid_h - border).max(0);
    let rows_h = rows as i32 * row_height;
    let vbar = rows_h > (inner_h - row_height).max(0);
    let bar = if vbar {
        metrics.scrollbar_size.max(0)
    } else {
        0
    };
    let usable = (grid_w - border - bar).max(120);
    let natural_sum: i32 = natural.iter().sum();
    let minimum_sum: i32 = minimum.iter().sum();
    let mut widths = natural.clone();
    if natural_sum <= usable {
        widths[flex_col] += usable - natural_sum;
    } else if minimum_sum <= usable {
        let total_slack: i32 = natural
            .iter()
            .zip(&minimum)
            .map(|(natural, minimum)| natural - minimum)
            .sum();
        let target_slack = usable - minimum_sum;
        if total_slack > 0 {
            let mut assigned = 0;
            let mut widest_slack = 0usize;
            for col in 0..count {
                let slack = natural[col] - minimum[col];
                if slack > natural[widest_slack] - minimum[widest_slack] {
                    widest_slack = col;
                }
                let extra =
                    (i64::from(slack) * i64::from(target_slack) / i64::from(total_slack)) as i32;
                widths[col] = minimum[col] + extra;
                assigned += extra;
            }
            widths[widest_slack] += target_slack - assigned;
        } else {
            widths = shrink_columns(&minimum, usable);
        }
    } else {
        widths = shrink_columns(&minimum, usable);
    }
    for (col, width) in widths.into_iter().enumerate() {
        if ui[grid].columns()[col].width() != width {
            ui[grid].set_column_width(col, width);
        }
    }
}

fn layout_detail(ui: &mut Ui<Msg>, state: &SchemaDoc, x: i32, y: i32, w: i32) {
    let margin = 4;
    let inner_w = (w - margin * 2).max(120);
    let mut cy = y + 4;
    set_bounds!(ui, state.detail_title, x + margin, cy, inner_w, 16);
    cy += 20;
    let label_w = if w < 360 { 76 } else { 90 };
    let edit_x = x + margin + label_w + 4;
    let edit_w = (x + margin + inner_w - edit_x).max(80);
    set_bounds!(ui, state.detail_labels[0], x + margin, cy + 3, label_w, 14);
    set_bounds!(ui, state.detail_help, edit_x, cy, edit_w, 42);
    cy += 42 + 4;
    for index in 0..8 {
        set_bounds!(
            ui,
            state.detail_labels[index + 1],
            x + margin,
            cy + 3,
            label_w,
            14
        );
        set_bounds!(ui, state.detail_edits[index], edit_x, cy, edit_w, 21);
        cy += 26;
    }
    cy += 4;
    set_bounds!(ui, state.cases_label, x + margin, cy + 3, 150, 14);
    let buttons_x = x + margin + 156;
    set_bounds!(ui, state.add_case_btn, buttons_x, cy, 70, 22);
    set_bounds!(ui, state.remove_case_btn, buttons_x + 74, cy, 88, 22);
    cy += 26;
    let cases_h = 78;
    set_bounds!(ui, state.cases_grid, x + margin, cy, inner_w, cases_h);
    fit_schema_grid_columns(ui, state.cases_grid, inner_w, cases_h, 2);
    if let Some(row) = state.selected_case.filter(|row| *row < state.cases.len()) {
        ui[state.cases_grid].set_selected(Some((row, 0)));
        ui[state.cases_grid].ensure_visible((row, 0));
    }
}

fn layout_groups(ui: &mut Ui<Msg>, state: &mut SchemaDoc, content_w: i32, h: i32) {
    let margin = 8;
    let full_w = (content_w - margin * 2).max(240);
    let edit_w = (full_w - 172).clamp(90, 240);
    set_bounds!(ui, state.new_group_edit, margin, 4, edit_w, 21);
    set_bounds!(ui, state.add_group_btn, margin + edit_w + 4, 4, 80, 22);
    set_bounds!(ui, state.remove_group_btn, margin + edit_w + 88, 4, 76, 22);
    set_bounds!(ui, state.groups_grid, margin, 34, full_w, (h - 62).max(200));
}

fn layout_enums(ui: &mut Ui<Msg>, state: &mut SchemaDoc, content_w: i32, h: i32) {
    let margin = 8;
    let full_w = (content_w - margin * 2).max(240);
    let offset = if state.enum_tile_link_visible { 22 } else { 0 };
    let top_y = 4 + offset;
    if state.enum_tile_link_visible {
        set_bounds!(ui, state.enum_layers_link, margin, 4, full_w, 16);
    } else {
        set_bounds!(ui, state.enum_layers_link, 0, 0, 1, 1);
    }
    let combo_w = (full_w * 28 / 100).clamp(120, 220);
    let choice_label_w = 68;
    let name_label_w = 40;
    let rename_w = 60;
    let add_enum_w = 104;
    let remove_enum_w = 116;
    let fixed = choice_label_w
        + 6
        + combo_w
        + 12
        + name_label_w
        + 6
        + rename_w
        + 4
        + add_enum_w
        + 4
        + remove_enum_w;
    let name_w = (full_w - fixed).clamp(70, 260);
    set_bounds!(
        ui,
        state.enum_pick_label,
        margin,
        top_y + 4,
        choice_label_w,
        14
    );
    set_bounds!(
        ui,
        state.enum_combo,
        margin + choice_label_w + 6,
        top_y,
        combo_w,
        21,
    );
    let name_x = margin + choice_label_w + 6 + combo_w + 12;
    set_bounds!(
        ui,
        state.enum_name_label,
        name_x,
        top_y + 4,
        name_label_w,
        14
    );
    set_bounds!(
        ui,
        state.enum_name_edit,
        name_x + name_label_w + 4,
        top_y,
        name_w,
        21,
    );
    let bx = name_x + name_label_w + 4 + name_w + 4;
    set_bounds!(ui, state.rename_enum_btn, bx, top_y, rename_w, 22);
    set_bounds!(
        ui,
        state.add_enum_btn,
        bx + rename_w + 4,
        top_y,
        add_enum_w,
        22
    );
    set_bounds!(
        ui,
        state.remove_enum_btn,
        bx + rename_w + 4 + add_enum_w + 4,
        top_y,
        remove_enum_w,
        22,
    );

    set_bounds!(ui, state.values_label, margin, 32 + offset, full_w, 14);
    let add_y = 50 + offset;
    let value_label_w = 42;
    let number_label_w = 56;
    let number_edit_w = 60;
    let add_value_w = 76;
    let remove_value_w = 92;
    let fixed_row = value_label_w
        + 4
        + number_label_w
        + 4
        + number_edit_w
        + 8
        + add_value_w
        + 4
        + remove_value_w;
    let value_edit_w = (full_w - fixed_row).clamp(80, 360);
    set_bounds!(
        ui,
        state.new_value_label_label,
        margin,
        add_y + 4,
        value_label_w,
        14
    );
    set_bounds!(
        ui,
        state.new_value_label_edit,
        margin + value_label_w + 4,
        add_y,
        value_edit_w,
        21,
    );
    let num_label_x = margin + value_label_w + 4 + value_edit_w + 8;
    set_bounds!(
        ui,
        state.new_value_id_label,
        num_label_x,
        add_y + 4,
        number_label_w,
        14
    );
    set_bounds!(
        ui,
        state.new_value_id_edit,
        num_label_x + number_label_w + 4,
        add_y,
        number_edit_w,
        21,
    );
    let add_value_x = num_label_x + number_label_w + 4 + number_edit_w + 8;
    set_bounds!(ui, state.add_value_btn, add_value_x, add_y, add_value_w, 22);
    set_bounds!(
        ui,
        state.remove_value_btn,
        add_value_x + add_value_w + 4,
        add_y,
        remove_value_w,
        22,
    );

    let grid_y = 76 + offset;
    let bottom_h = (h - grid_y - 8 - 218 - 4).clamp(72, 140);
    let grid_h = (h - 4 - bottom_h - 8 - grid_y).max(80);
    set_bounds!(ui, state.values_grid, margin, grid_y, full_w, grid_h);
    fit_schema_grid_columns(ui, state.values_grid, full_w, grid_h, 0);

    let bottom_y = h - 4 - bottom_h;
    let gap = 10;
    let left_w = ((full_w - gap) * 35 / 100)
        .clamp(220, 360)
        .min((full_w - gap - 260).max(180));
    let right_x = margin + left_w + gap;
    let right_w = (full_w - left_w - gap).max(180);

    // Flags: a list of existing flags with an input row below it.
    set_bounds!(ui, state.flags_label, margin, bottom_y, left_w, 14);
    let input_y = bottom_y + bottom_h - 22;
    let flag_label_y = (input_y - 16).max(bottom_y + 16);
    let list_h = (flag_label_y - 2 - (bottom_y + 16)).max(22);
    set_bounds!(ui, state.flags_list, margin, bottom_y + 16, left_w, list_h);
    set_bounds!(ui, state.flag_label, margin, flag_label_y, left_w, 14);
    let add_flag_w = 70;
    let remove_flag_w = 88;
    let flag_edit_w = (left_w - add_flag_w - 4 - remove_flag_w - 4).max(50);
    set_bounds!(ui, state.flag_edit, margin, input_y, flag_edit_w, 21);
    let add_flag_x = margin + flag_edit_w + 4;
    set_bounds!(ui, state.add_flag_btn, add_flag_x, input_y, add_flag_w, 22);
    set_bounds!(
        ui,
        state.remove_flag_btn,
        add_flag_x + add_flag_w + 4,
        input_y,
        remove_flag_w,
        22,
    );

    // Attributes of the selected value.
    set_bounds!(ui, state.attrs_label, right_x, bottom_y, right_w, 14);
    let attr_y = input_y;
    let attr_grid_h = (attr_y - 4 - (bottom_y + 16)).max(22);
    set_bounds!(
        ui,
        state.attrs_grid,
        right_x,
        bottom_y + 16,
        right_w,
        attr_grid_h
    );
    fit_schema_grid_columns(ui, state.attrs_grid, right_w, attr_grid_h, 1);

    let add_attr_w = 96;
    let remove_attr_w = 116;
    let buttons_w = add_attr_w + 4 + remove_attr_w + 8;
    let controls_w = (right_w - buttons_w).max(120);
    let label_total = 40 + 4 + 42 + 4 + 6;
    let edits_total = (controls_w - label_total).max(52);
    let name_edit_w = (edits_total * 45 / 100).max(28);
    let value_edit_w = (edits_total - name_edit_w).max(28);
    let x = right_x;
    set_bounds!(ui, state.attr_name_label, x, attr_y + 4, 40, 14);
    set_bounds!(ui, state.attr_edit, x + 44, attr_y, name_edit_w, 21);
    let value_label_x = x + 44 + name_edit_w + 6;
    set_bounds!(
        ui,
        state.attr_value_label,
        value_label_x,
        attr_y + 4,
        42,
        14
    );
    set_bounds!(
        ui,
        state.attr_value_edit,
        value_label_x + 46,
        attr_y,
        value_edit_w,
        21,
    );
    let buttons_x = x + right_w - remove_attr_w - 4 - add_attr_w;
    set_bounds!(ui, state.add_attr_btn, buttons_x, attr_y, add_attr_w, 22);
    set_bounds!(
        ui,
        state.remove_attr_btn,
        buttons_x + add_attr_w + 4,
        attr_y,
        remove_attr_w,
        22,
    );
}

fn layout_layouts(ui: &mut Ui<Msg>, state: &mut SchemaDoc, content_w: i32, h: i32) {
    let margin = 8;
    let full_w = (content_w - margin * 2).max(240);
    let combo_w = (full_w * 30 / 100).clamp(160, 260);
    set_bounds!(ui, state.layout_combo, margin, 4, combo_w, 21);
    set_bounds!(
        ui,
        state.layout_summary,
        margin + combo_w + 8,
        8,
        (full_w - combo_w - 8).max(60),
        16,
    );
    let has_encodings = !ui[state.layout_encodings_summary].caption().is_empty();
    let by = if has_encodings { 46 } else { 26 };
    if has_encodings {
        set_bounds!(ui, state.layout_encodings_summary, margin, 25, full_w, 18,);
    } else {
        set_bounds!(ui, state.layout_encodings_summary, 0, 0, 1, 1);
    }
    set_bounds!(ui, state.layout_up_btn, margin, by, 54, 22);
    set_bounds!(ui, state.layout_down_btn, margin + 58, by, 58, 22);
    set_bounds!(ui, state.layout_insert_btn, margin + 120, by, 62, 22);
    set_bounds!(ui, state.layout_remove_btn, margin + 186, by, 72, 22);

    let show_file_settings = !state.is_map_schema;
    for handle in [
        state.layout_file_label,
        state.layout_split_label,
        state.layout_builds_label,
    ] {
        ui[handle].set_visible(show_file_settings);
    }
    for handle in [state.layout_file_edit, state.layout_split_edit] {
        ui[handle].set_visible(show_file_settings);
    }
    for handle in state.layout_builds_checks {
        ui[handle].set_visible(show_file_settings);
    }
    let grid_y = by + 24;
    let file_row_space = if show_file_settings { 26 } else { 0 };
    let total_space = (h - 4 - grid_y - 29 - file_row_space).max(140);
    let min_main_h = 200;
    let min_header_h = 100;
    let header_grid_h = (total_space - min_main_h).clamp(min_header_h, 160);
    let grid_h = (total_space - header_grid_h).max(90);
    let file_row_y = grid_y + grid_h + 4;
    let header_row_y = if show_file_settings {
        file_row_y + 26
    } else {
        file_row_y
    };
    let header_grid_y = header_row_y + 25;
    let actual_header_grid_h = (h - 4 - header_grid_y).max(60);
    set_bounds!(ui, state.layout_grid, margin, grid_y, full_w, grid_h);
    fit_schema_grid_columns(
        ui,
        state.layout_grid,
        full_w,
        grid_h,
        super::LAYOUT_COL_ITEM,
    );

    let file_label_w = 30;
    let split_label_w = 88;
    let split_edit_w = 56;
    let builds_label_w = 44;
    let build_gap = 4;
    let build_widths = [54, 50, 64, 44, 68];
    let builds_span =
        build_widths.iter().sum::<i32>() + build_gap * (build_widths.len() as i32 - 1);
    let file_edit_w = ((full_w * 32) / 100).clamp(110, 250).min(
        (full_w
            - file_label_w
            - 4
            - 8
            - split_label_w
            - 4
            - split_edit_w
            - 8
            - builds_label_w
            - 4
            - builds_span)
            .max(60),
    );
    set_bounds!(
        ui,
        state.layout_file_label,
        margin,
        file_row_y + 4,
        file_label_w,
        14,
    );
    set_bounds!(
        ui,
        state.layout_file_edit,
        margin + file_label_w + 4,
        file_row_y,
        file_edit_w,
        21,
    );
    let split_x = margin + file_label_w + 4 + file_edit_w + 8;
    set_bounds!(
        ui,
        state.layout_split_label,
        split_x,
        file_row_y + 4,
        split_label_w,
        14,
    );
    set_bounds!(
        ui,
        state.layout_split_edit,
        split_x + split_label_w + 4,
        file_row_y,
        split_edit_w,
        21,
    );
    let builds_x = split_x + split_label_w + 4 + split_edit_w + 8;
    set_bounds!(
        ui,
        state.layout_builds_label,
        builds_x,
        file_row_y + 4,
        builds_label_w,
        14,
    );
    let mut build_x = builds_x + builds_label_w + 4;
    for (index, handle) in state.layout_builds_checks.into_iter().enumerate() {
        let width = build_widths[index];
        set_bounds!(ui, handle, build_x, file_row_y + 2, width, 17);
        build_x += width + build_gap;
    }
    set_bounds!(
        ui,
        state.layout_header_label,
        margin,
        header_row_y + 4,
        90,
        14
    );
    set_bounds!(
        ui,
        state.layout_header_add_btn,
        margin + 96,
        header_row_y,
        86,
        22
    );
    set_bounds!(
        ui,
        state.layout_header_remove_btn,
        margin + 96 + 90,
        header_row_y,
        100,
        22,
    );
    let magic_w = 110;
    let magic_label_w = 44;
    let magic_x = margin + full_w - magic_label_w - 4 - magic_w;
    set_bounds!(
        ui,
        state.layout_magic_label,
        magic_x,
        header_row_y + 4,
        magic_label_w,
        14,
    );
    set_bounds!(
        ui,
        state.layout_header_magic_edit,
        magic_x + magic_label_w + 4,
        header_row_y,
        magic_w,
        21,
    );
    set_bounds!(
        ui,
        state.layout_header_grid,
        margin,
        header_grid_y,
        full_w,
        actual_header_grid_h,
    );
    fit_schema_grid_columns(
        ui,
        state.layout_header_grid,
        full_w,
        actual_header_grid_h,
        2,
    );
    if let Some(row) = state.selected_layout_item.as_ref().and_then(|selected| {
        state
            .layout_rows
            .iter()
            .position(|meta| &meta.path == selected)
    }) {
        ui[state.layout_grid].ensure_visible((row, 0));
    }
}

fn layout_sample(ui: &mut Ui<Msg>, state: &mut SchemaDoc, content_w: i32, h: i32) {
    let wide = content_w >= 720;
    let margin = 8;
    let full_w = (content_w - margin * 2).max(240);
    if wide {
        let list_w = 210;
        let list_h = (h - 40).max(240);
        set_bounds!(ui, state.sample_records, margin, 8, list_w, list_h);
        let records_w = crate::list_style::report_usable_width(
            ui,
            state.sample_records,
            list_w,
            state.sample_record_rows.len(),
        );
        ui[state.sample_records].set_column_width(0, records_w);
        let right_x = margin + list_w + 8;
        let right_w = (content_w - right_x - margin).max(260);
        let combo_w = right_w.min(170);
        set_bounds!(ui, state.sample_layout_label, right_x, 12, 46, 14);
        set_bounds!(ui, state.sample_layout_combo, right_x + 48, 8, combo_w, 21);
        set_bounds!(
            ui,
            state.sample_info,
            right_x + 48 + combo_w + 8,
            10,
            (right_w - combo_w - 56).max(60),
            16,
        );
        set_bounds!(ui, state.sample_error, right_x, 34, right_w, 16);
        let top_y = 52;
        let avail_h = (h - top_y - 16).max(200);
        let hex_w = ((right_w - 8) * 55 / 100).max(200);
        let fields_w = (right_w - 8 - hex_w).max(160);
        set_bounds!(ui, state.sample_hex, right_x, top_y, hex_w, avail_h);
        state.sample_hex_width = hex_w;
        state.sample_hex_height = avail_h;
        set_bounds!(
            ui,
            state.sample_fields_grid,
            right_x + hex_w + 8,
            top_y,
            fields_w,
            avail_h,
        );
        let metrics = ui.theme_metrics();
        // Leave room for the field border and vertical scroll bar so the grid
        // never shows a horizontal scroll bar; size the name column to fit
        // the longest field path and let the bytes column take the rest.
        let inner =
            (fields_w - 2 * metrics.field_border.max(0) - metrics.scrollbar_size.max(0) - 4)
                .max(120);
        let range_text_w = state
            .sample_field_ranges
            .iter()
            .map(|range| {
                ui.text_size(
                    &format!("{}..{}", range.range.start, range.range.end),
                    false,
                )
                .width
            })
            .max()
            .unwrap_or(0)
            .max(ui.text_size("Range", false).width)
            + 14;
        let range_w = range_text_w.clamp(54, 110);
        let bytes_w = (ui.text_size("Bytes", false).width + 14).max(64);
        let field_text_w = state
            .sample_field_ranges
            .iter()
            .map(|range| ui.text_size(&range.path, false).width)
            .max()
            .unwrap_or(0)
            .max(ui.text_size("Field", false).width)
            + 14;
        let field_w = field_text_w
            .max(80)
            .min((inner - range_w - bytes_w).max(80));
        let range_w = range_w.min((inner - field_w - bytes_w.min(inner / 3)).max(54));
        let bytes_w = (inner - field_w - range_w).max(50);
        ui[state.sample_fields_grid].set_column_width(0, field_w);
        ui[state.sample_fields_grid].set_column_width(1, range_w);
        ui[state.sample_fields_grid].set_column_width(2, bytes_w);
        reveal_sample_field(ui, state);
    } else {
        set_bounds!(ui, state.sample_records, margin, 8, full_w, 110);
        let records_w = crate::list_style::report_usable_width(
            ui,
            state.sample_records,
            full_w,
            state.sample_record_rows.len(),
        );
        ui[state.sample_records].set_column_width(0, records_w);
        let combo_w = full_w.saturating_sub(48).min(150);
        set_bounds!(ui, state.sample_layout_label, margin, 128, 46, 14);
        set_bounds!(ui, state.sample_layout_combo, margin + 48, 124, combo_w, 21);
        set_bounds!(
            ui,
            state.sample_info,
            margin + 48 + combo_w + 8,
            127,
            (full_w - combo_w - 56).max(60),
            16,
        );
        set_bounds!(ui, state.sample_error, margin, 150, full_w, 16);
        let hex_w = full_w;
        let hex_h = 160;
        set_bounds!(ui, state.sample_hex, margin, 170, hex_w, hex_h);
        state.sample_hex_width = hex_w;
        state.sample_hex_height = hex_h;
        set_bounds!(ui, state.sample_fields_grid, margin, 338, full_w, 160);
        reveal_sample_field(ui, state);
    }
    // Ensure the hex view uses the newly laid-out size on the next paint.
    draw_hex(ui, state);
}

fn reveal_sample_field(ui: &mut Ui<Msg>, state: &SchemaDoc) {
    let field = state.selected_field.as_ref().map(ToString::to_string);
    if let Some(row) = field.and_then(|path| {
        state
            .sample_field_ranges
            .iter()
            .position(|range| range.path == path)
    }) {
        ui[state.sample_fields_grid].set_selected(Some((row, 0)));
        ui[state.sample_fields_grid].ensure_visible((row, 0));
    }
}

/// Redraws the sample byte view after a theme or color scheme change.
pub(super) fn refresh_theme(ui: &mut Ui<Msg>, state: &SchemaDoc) {
    draw_hex(ui, state);
}
