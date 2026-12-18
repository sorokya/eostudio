//! Widgets, refresh and layout for the schema editor document.

use bevel::{
    Button, Canvas, Color, ColorRole, Column, ComboBox, ComboStyle, Edit, Grid, GridColumn, Handle,
    Image, ImageList, Label, ListItem, ListView, ListViewStyle, Memo, PageControl, Panel, Point,
    Rect, ScrollBars, ScrollBox, TabSheet, TextColor, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, record_icon};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, Value, refs_to_ids};
use eostudio_core::schema::{Role, Schema};
use eostudio_core::schema_edit::encode_sample;

use super::{
    DETAIL_EDIT_KEYS, DETAIL_EDIT_LABELS, DETAIL_HELP_LABEL, FIELD_COL_COUNT, FIELD_COL_LABEL,
    SampleRecordRow, SchemaDoc, TAB_CAPTIONS, TAB_ENUMS, TAB_FIELDS, TAB_GROUPS, TAB_LAYOUTS,
    TAB_SAMPLE, flatten_fields, flatten_layout, format_attr_value, format_condition,
    format_default, format_default_toml, format_field_bounds, format_field_type, format_ref,
    format_roles, locate_field,
};
use crate::msg::{Msg, SchemaMsg};

const DETAIL_ROW_H: i32 = 28;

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
) -> SchemaDoc {
    let pages = ui.add(
        root,
        PageControl::new()
            .ctrl_tab_pages(false)
            .accessible_name("Schema tabs")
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
    for caption in TAB_CAPTIONS {
        let sheet = ui.add(pages, TabSheet::new(caption));
        let scroll = ui.add(
            sheet,
            ScrollBox::new()
                .align(bevel::Align::Client)
                .bounds(0, 0, 640, 200),
        );
        sheets_vec.push(sheet);
        scrolls_vec.push(scroll);
    }
    let sheets: [Handle<TabSheet>; 5] = sheets_vec.try_into().expect("five sheets");
    let scrolls: [Handle<ScrollBox>; 5] = scrolls_vec.try_into().expect("five scrolls");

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
        scrolls[TAB_FIELDS],
        fields_btn(
            "Add Field",
            SchemaMsg::AddField {
                doc: doc_key.clone(),
                name: None,
            },
        ),
    );
    let remove_field_btn = ui.add(
        scrolls[TAB_FIELDS],
        fields_btn(
            "Remove",
            SchemaMsg::RemoveField {
                doc: doc_key.clone(),
            },
        ),
    );
    let description_label = ui.add(
        scrolls[TAB_FIELDS],
        label("Description:", false).bounds(0, 0, 70, 14),
    );
    let description_edit = ui.add(
        scrolls[TAB_FIELDS],
        Edit::new("")
            .accessible_name("Description")
            .hint("Schema description (shown in empty record editors)")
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
    let fields_grid = ui.add(
        scrolls[TAB_FIELDS],
        Grid::new()
            .accessible_name("Fields")
            .row_select(true)
            .indicator(false)
            .bounds(0, 0, 600, 300)
            .column(GridColumn::new("Name").width(96))
            .column(GridColumn::new("Type").width(72))
            .column(GridColumn::new("Min/Max").width(68))
            .column(GridColumn::new("Default").width(52))
            .column(GridColumn::new("Label").width(92))
            .column(GridColumn::new("Group").width(72))
            .column(GridColumn::new("Roles").width(100))
            .column(GridColumn::new("Ref").width(70))
            .column(GridColumn::new("Tooltip").width(42).check())
            .column(GridColumn::new("Widget").width(56))
            .column(GridColumn::new("Reserved").width(56).check())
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
    let detail_title = ui.add(
        scrolls[TAB_FIELDS],
        label("Select a field", true).bounds(0, 0, 200, 16),
    );
    let detail_label_handles: Vec<Handle<Label>> = std::iter::once(DETAIL_HELP_LABEL)
        .chain(DETAIL_EDIT_LABELS.iter().copied())
        .map(|caption| {
            ui.add(
                scrolls[TAB_FIELDS],
                label(caption, false).bounds(0, 0, 80, 14),
            )
        })
        .collect();
    let detail_help = ui.add(
        scrolls[TAB_FIELDS],
        Memo::new("")
            .accessible_name("Field help")
            .word_wrap(true)
            .scroll_bars(ScrollBars::Vertical)
            .hint("Help text shown in the editor help strip for this field")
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
                scrolls[TAB_FIELDS],
                Edit::new("")
                    .accessible_name(name)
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
    let cases_label = ui.add(
        scrolls[TAB_FIELDS],
        label("Cases", true).bounds(0, 0, 100, 14),
    );
    let add_case_btn = ui.add(
        scrolls[TAB_FIELDS],
        Button::new("Add Case")
            .bounds(0, 0, 70, 22)
            .on_click(Msg::Schema(SchemaMsg::AddCase {
                doc: doc_key.clone(),
            })),
    );
    let remove_case_btn = ui.add(
        scrolls[TAB_FIELDS],
        Button::new("Remove Case")
            .bounds(0, 0, 84, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveCase {
                doc: doc_key.clone(),
            })),
    );
    let cases_grid = ui.add(
        scrolls[TAB_FIELDS],
        Grid::new()
            .accessible_name("Cases")
            .row_select(true)
            .indicator(false)
            .bounds(0, 0, 400, 160)
            .column(GridColumn::new("When").width(125))
            .column(GridColumn::new("Label").width(90))
            .column(GridColumn::new("Help").width(130))
            .column(GridColumn::new("Unit").width(55))
            .column(GridColumn::new("Ref").width(72))
            .column(GridColumn::new("Widget").width(62))
            .column(GridColumn::new("Labels").width(110))
            .column(GridColumn::new("Roles").width(110))
            .column(GridColumn::new("Min").width(48))
            .column(GridColumn::new("Max").width(48))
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
        scrolls[TAB_GROUPS],
        Edit::new("")
            .accessible_name("New group")
            .hint("New group name")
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
        scrolls[TAB_GROUPS],
        Button::new("Add Group")
            .bounds(0, 0, 80, 22)
            .on_click(Msg::Schema(SchemaMsg::AddGroup {
                doc: doc_key.clone(),
            })),
    );
    let remove_group_btn = ui.add(
        scrolls[TAB_GROUPS],
        Button::new("Remove")
            .bounds(0, 0, 76, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveGroup {
                doc: doc_key.clone(),
            })),
    );
    let groups_grid = ui.add(
        scrolls[TAB_GROUPS],
        Grid::new()
            .accessible_name("Groups")
            .row_select(true)
            .bounds(0, 0, 500, 300)
            .column(GridColumn::new("Name").width(130))
            .column(GridColumn::new("Help").width(190))
            .column(GridColumn::new("Applies").width(140))
            .column(GridColumn::new("Detail label").width(130))
            .column(GridColumn::new("Detail help").width(180))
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
        scrolls[TAB_ENUMS],
        label("Enum:", false).bounds(0, 0, 44, 14),
    );
    let enum_combo = ui.add(
        scrolls[TAB_ENUMS],
        ComboBox::new()
            .accessible_name("Enum")
            .style(ComboStyle::DropDownList)
            .hint("Enum to edit")
            .bounds(0, 0, 220, 21)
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
    let enum_name_label = ui.add(
        scrolls[TAB_ENUMS],
        label("Name:", false).bounds(0, 0, 44, 14),
    );
    let enum_name_edit = ui.add(
        scrolls[TAB_ENUMS],
        Edit::new("")
            .accessible_name("Enum name")
            .hint("Enum name (used by fields)")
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
        scrolls[TAB_ENUMS],
        Button::new("Rename")
            .bounds(0, 0, 60, 22)
            .on_click(Msg::Schema(SchemaMsg::RenameEnum {
                doc: doc_key.clone(),
            })),
    );
    let add_enum_btn = ui.add(
        scrolls[TAB_ENUMS],
        Button::new("Add")
            .bounds(0, 0, 44, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnum {
                doc: doc_key.clone(),
            })),
    );
    let remove_enum_btn = ui.add(
        scrolls[TAB_ENUMS],
        Button::new("Remove")
            .bounds(0, 0, 64, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnum {
                doc: doc_key.clone(),
            })),
    );
    let values_label = ui.add(
        scrolls[TAB_ENUMS],
        label("Values", true).bounds(0, 0, 100, 14),
    );
    let new_value_label_label = ui.add(
        scrolls[TAB_ENUMS],
        label("Label:", false).bounds(0, 0, 40, 14),
    );
    let new_value_label_edit = ui.add(
        scrolls[TAB_ENUMS],
        Edit::new("")
            .accessible_name("Value label")
            .hint("Value label")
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
    let new_value_id_label = ui.add(scrolls[TAB_ENUMS], label("Id:", false).bounds(0, 0, 22, 14));
    let new_value_id_edit = ui.add(
        scrolls[TAB_ENUMS],
        Edit::new("")
            .accessible_name("Value id")
            .hint("Stored number")
            .bounds(0, 0, 50, 21)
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
        scrolls[TAB_ENUMS],
        Button::new("Add Value")
            .bounds(0, 0, 72, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnumValue {
                doc: doc_key.clone(),
            })),
    );
    let remove_value_btn = ui.add(
        scrolls[TAB_ENUMS],
        Button::new("Remove")
            .bounds(0, 0, 64, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnumValue {
                doc: doc_key.clone(),
            })),
    );
    let values_grid = ui.add(
        scrolls[TAB_ENUMS],
        Grid::new()
            .row_select(true)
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
    let flag_label = ui.add(
        scrolls[TAB_ENUMS],
        label("Flag:", false).bounds(0, 0, 36, 14),
    );
    let flag_edit = ui.add(
        scrolls[TAB_ENUMS],
        Edit::new("")
            .accessible_name("Flag")
            .hint("New flag name")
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
        scrolls[TAB_ENUMS],
        Button::new("Add Flag")
            .bounds(0, 0, 72, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnumFlag {
                doc: doc_key.clone(),
            })),
    );
    let remove_flag_btn = ui.add(
        scrolls[TAB_ENUMS],
        Button::new("Remove")
            .bounds(0, 0, 64, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnumFlag {
                doc: doc_key.clone(),
            })),
    );
    let attrs_label = ui.add(
        scrolls[TAB_ENUMS],
        label("Attributes", true).bounds(0, 0, 200, 14),
    );
    let attrs_grid = ui.add(
        scrolls[TAB_ENUMS],
        Grid::new()
            .accessible_name("Attributes")
            .row_select(true)
            .bounds(0, 0, 400, 120)
            .column(GridColumn::new("Attribute").width(150).read_only())
            .column(GridColumn::new("Value").width(250))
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
        scrolls[TAB_ENUMS],
        label("Name:", false).bounds(0, 0, 44, 14),
    );
    let attr_edit = ui.add(
        scrolls[TAB_ENUMS],
        Edit::new("")
            .accessible_name("Attribute name")
            .hint("Attribute name")
            .bounds(0, 0, 120, 21)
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
        scrolls[TAB_ENUMS],
        label("Value:", false).bounds(0, 0, 42, 14),
    );
    let attr_value_edit = ui.add(
        scrolls[TAB_ENUMS],
        Edit::new("")
            .accessible_name("Attribute value")
            .hint("Attribute value")
            .bounds(0, 0, 120, 21)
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
        scrolls[TAB_ENUMS],
        Button::new("Add Attr")
            .bounds(0, 0, 68, 22)
            .on_click(Msg::Schema(SchemaMsg::AddEnumAttr {
                doc: doc_key.clone(),
            })),
    );
    let remove_attr_btn = ui.add(
        scrolls[TAB_ENUMS],
        Button::new("Remove")
            .bounds(0, 0, 64, 22)
            .on_click(Msg::Schema(SchemaMsg::RemoveEnumAttr {
                doc: doc_key.clone(),
            })),
    );

    // Layouts tab.
    let layout_combo = ui.add(
        scrolls[TAB_LAYOUTS],
        ComboBox::new()
            .accessible_name("Layout")
            .style(ComboStyle::DropDownList)
            .hint("Binary layout to inspect")
            .bounds(0, 0, 180, 21)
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
        scrolls[TAB_LAYOUTS],
        label("", false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 16),
    );
    let layout_up_btn = ui.add(
        scrolls[TAB_LAYOUTS],
        Button::new("Up")
            .bounds(0, 0, 54, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutMove {
                doc: doc_key.clone(),
                row: usize::MAX,
                delta: -1,
            })),
    );
    let layout_down_btn = ui.add(
        scrolls[TAB_LAYOUTS],
        Button::new("Down")
            .bounds(0, 0, 58, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutMove {
                doc: doc_key.clone(),
                row: usize::MAX,
                delta: 1,
            })),
    );
    let layout_insert_btn = ui.add(
        scrolls[TAB_LAYOUTS],
        Button::new("Insert")
            .bounds(0, 0, 58, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutInsert {
                doc: doc_key.clone(),
            })),
    );
    let layout_remove_btn = ui.add(
        scrolls[TAB_LAYOUTS],
        Button::new("Remove")
            .bounds(0, 0, 66, 22)
            .on_click(Msg::Schema(SchemaMsg::LayoutRemove {
                doc: doc_key.clone(),
            })),
    );
    let layout_grid = ui.add(
        scrolls[TAB_LAYOUTS],
        Grid::new()
            .accessible_name("Layout items")
            .row_select(true)
            .bounds(0, 0, 500, 320)
            .column(GridColumn::new("Item").width(130).read_only())
            .column(GridColumn::new("Field").width(110))
            .column(GridColumn::new("Encoding").width(120))
            .column(GridColumn::new("Length/Count").width(110).read_only())
            .column(GridColumn::new("Reserved").width(68).check())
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

    let layout_magic_label = ui.add(
        scrolls[TAB_LAYOUTS],
        label("Magic:", false).bounds(0, 0, 44, 14),
    );
    let layout_header_magic_edit = ui.add(
        scrolls[TAB_LAYOUTS],
        Edit::new("")
            .accessible_name("Header magic")
            .hint("Header magic, e.g. EIF")
            .bounds(0, 0, 120, 21)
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
        scrolls[TAB_LAYOUTS],
        Button::new("Add")
            .bounds(0, 0, 50, 22)
            .on_click(Msg::Schema(SchemaMsg::HeaderAdd {
                doc: doc_key.clone(),
            })),
    );
    let layout_header_remove_btn = ui.add(
        scrolls[TAB_LAYOUTS],
        Button::new("Remove")
            .bounds(0, 0, 64, 22)
            .on_click(Msg::Schema(SchemaMsg::HeaderRemove {
                doc: doc_key.clone(),
            })),
    );
    let layout_header_grid = ui.add(
        scrolls[TAB_LAYOUTS],
        Grid::new()
            .accessible_name("Layout header")
            .row_select(true)
            .bounds(0, 0, 400, 90)
            .column(GridColumn::new("Role").width(110))
            .column(GridColumn::new("Encoding").width(90))
            .column(GridColumn::new("Name").width(180))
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
        scrolls[TAB_SAMPLE],
        ListView::new()
            .accessible_name("Sample records")
            .style(ListViewStyle::Report)
            .row_select(true)
            .show_header(true)
            .images(sample_images.clone())
            .column(Column::new("Record").width(180))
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
        scrolls[TAB_SAMPLE],
        label("Layout:", false).bounds(0, 0, 48, 14),
    );
    let sample_layout_combo = ui.add(
        scrolls[TAB_SAMPLE],
        ComboBox::new()
            .accessible_name("Sample layout")
            .style(ComboStyle::DropDownList)
            .hint("Layout used to encode the sample record")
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
        scrolls[TAB_SAMPLE],
        label("", false)
            .text_color(ColorRole::GrayText)
            .bounds(0, 0, 200, 16),
    );
    let sample_error = ui.add(
        scrolls[TAB_SAMPLE],
        label("", false)
            .text_color(ColorRole::ErrorText)
            .bounds(0, 0, 200, 16)
            .visible(false),
    );
    let sample_hex = ui.add(
        scrolls[TAB_SAMPLE],
        Canvas::new()
            .color(Color::rgb(0xffffff))
            .bounds(0, 0, 300, 200),
    );
    let sample_fields_grid = ui.add(
        scrolls[TAB_SAMPLE],
        Grid::new()
            .accessible_name("Sample fields")
            .row_select(true)
            .bounds(0, 0, 220, 200)
            .column(GridColumn::new("Field").width(130).read_only())
            .column(GridColumn::new("Range").width(64).read_only())
            .column(GridColumn::new("Bytes").width(110).read_only())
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

    let mut state = SchemaDoc {
        table: table.to_owned(),
        doc: doc_key.clone(),
        root,
        pages,
        sheets,
        scrolls,
        width: 900,
        height: 600,
        active_tab: 0,
        fields_grid,
        field_rows: Vec::new(),
        selected_field: None,
        detail_title,
        detail_labels,
        detail_help,
        detail_edits,
        description_label,
        description_edit,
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
        layout_grid,
        layout_rows: Vec::new(),
        selected_layout_item: None,
        layout_up_btn,
        layout_down_btn,
        layout_insert_btn,
        layout_remove_btn,
        layout_magic_label,
        layout_header_magic_edit,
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
    let records = sample_records(project, &state.table);
    for (key, record) in records {
        let name = record_display_name(schema, &key, &record);
        let thumb = record_icon(project, &state.table, &record);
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
    ui[state.sample_records].select(selected);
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

pub(super) fn refresh_all(ui: &mut Ui<Msg>, state: &mut SchemaDoc, project: &Project) {
    let Some(schema) = project.schema(&state.table).cloned() else {
        return;
    };
    refresh_fields(ui, state, &schema);
    refresh_groups(ui, state, &schema);
    refresh_enums(ui, state, &schema);
    refresh_layouts(ui, state, &schema);
    refresh_sample(ui, state, &schema, project);
}

fn refresh_fields(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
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
    let cells: Vec<Vec<String>> = state
        .field_rows
        .iter()
        .map(|meta| {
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
                format_field_type(field),
                format_field_bounds(field),
                format_default(field.default.as_ref()),
                field.hints.label.clone().unwrap_or_default(),
                field.hints.group.clone().unwrap_or_default(),
                format_roles(&field.roles),
                format_ref(field.reference.as_ref()),
                field.hints.tooltip.to_string(),
                field.hints.widget.clone().unwrap_or_default(),
                field.reserved.to_string(),
            ]
        })
        .collect();
    ui[state.fields_grid].set_cells(cells);
    let selected_row = state.selected_field.as_ref().and_then(|selected| {
        state
            .field_rows
            .iter()
            .position(|meta| &meta.path == selected)
    });
    ui[state.fields_grid].select(selected_row.map(|row| (row, 0)));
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

    // Master-detail form and cases for the selected field.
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
            format_field_type(field)
        ));
        let help_value = field.hints.help.clone().unwrap_or_default();
        if ui[state.detail_help].text() != help_value {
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
            if ui[edit].text() != value {
                ui[edit].set_text(value.clone());
                ui[edit].select(0, 0);
            }
            ui[edit].set_hint(value);
            ui[edit].set_enabled(true);
        }
        ui[state.detail_title].set_enabled(true);
    } else {
        ui[state.detail_title].set_caption("Select a field");
        if !ui[state.detail_help].text().is_empty() {
            ui[state.detail_help].set_text("");
        }
        ui[state.detail_help].set_enabled(false);
        for edit in state.detail_edits {
            if !ui[edit].text().is_empty() {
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
    let description = schema.description.clone().unwrap_or_default();
    if ui[state.description_edit].text() != description {
        ui[state.description_edit].set_text(description);
        ui[state.description_edit].select(0, 0);
    }
    ui[state.description_edit].set_enabled(true);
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
        ui[state.cases_grid].select(Some((row, 0)));
    } else {
        state.selected_case = None;
        ui[state.cases_grid].select(None);
    }
    ui[state.cases_label].set_caption(format!(
        "Cases of {} ({})",
        field.as_ref().map(|f| f.name.as_str()).unwrap_or("—"),
        cases.len()
    ));
    ui[state.add_case_btn].set_enabled(field.is_some());
    ui[state.remove_case_btn].set_enabled(field.is_some() && state.selected_case.is_some());
    ui[state.remove_field_btn].set_enabled(field.is_some());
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

fn set_combo(ui: &mut Ui<Msg>, combo: Handle<ComboBox<Msg>>, items: &[String], selected: usize) {
    ui[combo].set_items(items.iter().cloned());
    if items.is_empty() {
        ui[combo].select(None);
    } else {
        ui[combo].select(Some(selected.min(items.len() - 1)));
    }
}

fn refresh_enums(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema) {
    state.enum_names = schema.enums.keys().cloned().collect();
    if state.selected_enum >= state.enum_names.len() {
        state.selected_enum = state.enum_names.len().saturating_sub(1);
    }
    set_combo(ui, state.enum_combo, &state.enum_names, state.selected_enum);
    let enum_def = state.selected_enum_def(schema).cloned();
    if enum_def.is_some() {
        let name = state
            .enum_names
            .get(state.selected_enum)
            .cloned()
            .unwrap_or_default();
        if ui[state.enum_name_edit].text() != name {
            ui[state.enum_name_edit].set_text(name);
        }
        state.enum_name_text = state
            .enum_names
            .get(state.selected_enum)
            .cloned()
            .unwrap_or_default();
    } else {
        ui[state.enum_name_edit].set_text("");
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
    if let Some(selected) = &state.selected_enum_value
        && !state.enum_values.iter().any(|(label, _)| label == selected)
    {
        state.selected_enum_value = None;
    }
    if state.selected_enum_value.is_none() {
        state.selected_enum_value = state.enum_values.first().map(|(label, _)| label.clone());
    }
    let mut columns = vec![
        GridColumn::new("Value").width(130),
        GridColumn::new("Id").width(54),
    ];
    for flag in &state.flag_names {
        columns.push(GridColumn::new(flag.clone()).width(78).check());
    }
    columns.push(GridColumn::new("Attributes").width(190).read_only());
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
    ui[state.values_grid].select(selected_row.map(|row| (row, 0)));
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
    set_combo(
        ui,
        state.layout_combo,
        &state.layout_names,
        state.selected_layout,
    );
    set_combo(
        ui,
        state.sample_layout_combo,
        &state.layout_names,
        state.sample_layout,
    );
    let format = state.selected_layout_name().map(str::to_owned);
    let Some(layout) = format.as_deref().and_then(|format| schema.layout(format)) else {
        state.layout_rows.clear();
        ui[state.layout_grid].set_cells(Vec::<Vec<String>>::new());
        ui[state.layout_summary].set_caption("No layouts");
        ui[state.layout_header_magic_edit].set_text("");
        ui[state.layout_header_grid].set_cells(Vec::<Vec<String>>::new());
        ui[state.layout_header_add_btn].set_enabled(false);
        ui[state.layout_header_remove_btn].set_enabled(false);
        return;
    };
    let magic = layout.header.magic.clone().unwrap_or_default();
    if ui[state.layout_header_magic_edit].text() != magic {
        ui[state.layout_header_magic_edit].set_text(magic);
        ui[state.layout_header_magic_edit].select(0, 0);
    }
    let header_cells: Vec<Vec<String>> = layout
        .header
        .items
        .iter()
        .map(|item| {
            vec![
                match item.role {
                    eostudio_core::schema::HeaderRole::Checksum => "checksum",
                    eostudio_core::schema::HeaderRole::RecordCount => "record_count",
                    eostudio_core::schema::HeaderRole::Version => "version",
                }
                .to_owned(),
                item.encoding.name().to_owned(),
                item.name.clone().unwrap_or_default(),
            ]
        })
        .collect();
    ui[state.layout_header_grid].set_cells(header_cells);
    ui[state.layout_header_add_btn].set_enabled(true);
    ui[state.layout_header_remove_btn].set_enabled(!layout.header.items.is_empty());
    let mut rows = Vec::new();
    flatten_layout(&layout.items, &schema.fields, &[], 0, &mut rows);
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
            vec![
                format!("{indent}{name}"),
                meta.field.clone().unwrap_or_default(),
                meta.encoding.clone(),
                meta.length_count.clone(),
                meta.reserved.to_string(),
            ]
        })
        .collect();
    ui[state.layout_grid].set_cells(cells);
    let selected_row = state.selected_layout_item.as_ref().and_then(|selected| {
        state
            .layout_rows
            .iter()
            .position(|meta| &meta.path == selected)
    });
    ui[state.layout_grid].select(selected_row.map(|row| (row, 0)));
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
    let magic = layout
        .header
        .magic
        .as_deref()
        .map(|magic| format!("magic {magic:?} · "))
        .unwrap_or_default();
    ui[state.layout_summary].set_caption(format!(
        "{magic}{} item(s), {} header item(s)",
        layout.items.len(),
        layout.header.items.len()
    ));
    let has_selected = state.selected_layout_item.is_some();
    ui[state.layout_up_btn].set_enabled(has_selected);
    ui[state.layout_down_btn].set_enabled(has_selected);
    ui[state.layout_remove_btn].set_enabled(has_selected);
    ui[state.layout_insert_btn].set_enabled(!layout.items.is_empty() || !schema.fields.is_empty());
}

fn refresh_sample(ui: &mut Ui<Msg>, state: &mut SchemaDoc, schema: &Schema, project: &Project) {
    if state.sample_record_rows.is_empty() {
        for (key, record) in sample_records(project, &state.table) {
            let name = record_display_name(schema, &key, &record);
            let thumb = record_icon(project, &state.table, &record);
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
            ui[state.sample_records].select(Some(row));
        }
    }
    let layout = state.sample_layout_name().map(str::to_owned);
    let record = state.sample_record.as_ref().and_then(|key| {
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
            ui[state.sample_fields_grid].select(selected_row.map(|row| (row, 0)));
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
    ui[state.sample_hex].draw(move |d| {
        d.fill_rect(Rect::new(0, 0, width, height), Color::rgb(0xffffff));
        d.frame_rect(Rect::new(0, 0, width, height), Color::rgb(0x9a9a9a));
        if bytes.is_empty() {
            d.text(Point::new(8, 8), "(no encoded bytes)", Color::rgb(0x707070));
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
                    Color::rgb(0x707070),
                );
                break;
            }
            let y = 6 + row as i32 * line_h;
            let offset = row * per_line;
            d.text(
                Point::new(left, y),
                format!("{offset:04X}"),
                Color::rgb(0x707070),
            );
            for (index_in_row, byte) in chunk.iter().enumerate() {
                let index = offset + index_in_row;
                let x = left + offset_w + index_in_row as i32 * cell_w;
                let in_range = highlight
                    .as_ref()
                    .is_some_and(|range| range.contains(&index));
                if in_range {
                    d.fill_rect(
                        Rect::new(x - 2, y - 1, cell_w - 2, line_h - 4),
                        Color::rgb(0xffe6a0),
                    );
                }
                let color = if in_range {
                    Color::rgb(0x8a4a00)
                } else {
                    Color::rgb(0x202020)
                };
                d.text(Point::new(x, y), format!("{byte:02X}"), color);
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

pub(super) fn layout_schema_doc(ui: &mut Ui<Msg>, state: &mut SchemaDoc, width: i32, height: i32) {
    let w = width.max(360);
    let h = height.max(320);
    let content_w = (w - 8).max(320);
    layout_fields(ui, state, content_w, h);
    layout_groups(ui, state, content_w, h);
    layout_enums(ui, state, content_w, h);
    layout_layouts(ui, state, content_w, h);
    layout_sample(ui, state, content_w, h);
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
    let desired_detail_w = (content_w * 42 / 100).clamp(340, 680);
    let desired_grid_w = content_w - margin * 3 - desired_detail_w;
    // Side by side only when the fields grid keeps enough width for every
    // column; otherwise stack so the table gets the full document width
    // instead of clipping roles, labels and headers.
    let wide = content_w >= 900 && desired_grid_w >= 880;
    let (grid_w, grid_h, detail_x, detail_y, detail_w) = if wide {
        let grid_h = (h - 70).max(240);
        let grid_w = desired_grid_w.max(360);
        (grid_w, grid_h, margin * 2 + grid_w, 32, desired_detail_w)
    } else {
        let grid_h = ((h - 180) * 38 / 100).clamp(160, 320);
        let detail_y = 32 + grid_h + 12;
        (full_w, grid_h, margin, detail_y, full_w)
    };
    set_bounds!(ui, state.fields_grid, margin, 32, grid_w, grid_h);
    fit_schema_grid_columns(ui, state.fields_grid, grid_w, grid_h, FIELD_COL_LABEL);
    layout_detail(ui, state, detail_x, detail_y, detail_w, h);
    if let Some(row) = state.selected_field.as_ref().and_then(|selected| {
        state
            .field_rows
            .iter()
            .position(|meta| &meta.path == selected)
    }) {
        ui[state.fields_grid].ensure_visible((row, 0));
    }
}

/// Sizes a schema grid's columns to their headers and cell text. The chosen
/// flexible column takes the spare width so the table fills its pane without a
/// horizontal scrollbar at desktop sizes; narrower panes scroll instead of
/// truncating cells.
fn fit_schema_grid_columns(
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
    let mut widths = vec![0i32; count];
    for (col, width) in widths.iter_mut().enumerate() {
        let caption = ui[grid].columns()[col].caption().to_owned();
        let header_width = ui.text_size(&caption, false).width + 14;
        let mut cell_width = 0;
        for row in 0..rows {
            let text = ui[grid].cell(row, col);
            if text.is_empty() {
                continue;
            }
            cell_width = cell_width.max(ui.text_size(&text, false).width + 10);
        }
        *width = header_width.max(cell_width).clamp(40, 360);
    }
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let inner_h = (grid_h - border).max(0);
    let rows_h = rows as i32 * 24;
    let vbar = rows_h > (inner_h - 24).max(0);
    let bar = if vbar {
        metrics.scrollbar_size.max(0)
    } else {
        0
    };
    let usable = (grid_w - border - bar).max(120);
    let fixed: i32 = widths
        .iter()
        .enumerate()
        .filter(|(col, _)| *col != flex_col)
        .map(|(_, width)| *width)
        .sum();
    let spare = usable - fixed;
    if spare >= 64 {
        // Grow the flexible column into spare width, or shrink it (down to a
        // readable minimum) so the grid does not scroll sideways at desktop
        // sizes.
        widths[flex_col] = spare;
    }
    for (col, width) in widths.into_iter().enumerate() {
        if ui[grid].columns()[col].get_width() != width {
            ui[grid].set_column_width(col, width);
        }
    }
}

fn layout_detail(ui: &mut Ui<Msg>, state: &SchemaDoc, x: i32, y: i32, w: i32, _h: i32) {
    set_bounds!(ui, state.detail_title, x, y, w, 16);
    let mut cy = y + 22;
    let label_w = if w < 320 { 72 } else { 84 };
    let edit_x = x + label_w + 4;
    let edit_w = (w - label_w - 4).max(80);
    set_bounds!(ui, state.detail_labels[0], x, cy + 3, label_w, 14);
    set_bounds!(ui, state.detail_help, edit_x, cy, edit_w, 46);
    cy += 46 + 4;
    for index in 0..8 {
        set_bounds!(ui, state.detail_labels[index + 1], x, cy + 3, label_w, 14);
        set_bounds!(ui, state.detail_edits[index], edit_x, cy, edit_w, 21);
        cy += DETAIL_ROW_H;
    }
    set_bounds!(ui, state.cases_label, x, cy + 2, 140, 14);
    set_bounds!(ui, state.add_case_btn, x + 142, cy, 68, 22);
    set_bounds!(ui, state.remove_case_btn, x + 214, cy, 84, 22);
    cy += 26;
    set_bounds!(ui, state.cases_grid, x, cy, w, 210);
    fit_schema_grid_columns(ui, state.cases_grid, w, 210, 2);
    if let Some(row) = state.selected_case.filter(|row| *row < state.cases.len()) {
        ui[state.cases_grid].select(Some((row, 0)));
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
    set_bounds!(ui, state.enum_pick_label, margin, 8, 42, 14);
    set_bounds!(
        ui,
        state.enum_combo,
        margin + 46,
        4,
        (full_w - 46).min(260),
        21,
    );
    let buttons_w = 60 + 4 + 44 + 4 + 64;
    let name_w = (full_w - buttons_w - 8 - 46).clamp(80, 260);
    set_bounds!(ui, state.enum_name_label, margin, 34, 42, 14);
    set_bounds!(ui, state.enum_name_edit, margin + 46, 30, name_w, 21);
    let bx = margin + 46 + name_w + 4;
    set_bounds!(ui, state.rename_enum_btn, bx, 30, 60, 22);
    set_bounds!(ui, state.add_enum_btn, bx + 64, 30, 44, 22);
    set_bounds!(ui, state.remove_enum_btn, bx + 112, 30, 64, 22);

    set_bounds!(ui, state.values_label, margin, 58, full_w, 14);
    let fixed = 40 + 22 + 50 + 72 + 64 + 16;
    let new_label_w = (full_w - fixed - 8).clamp(60, 220);
    set_bounds!(ui, state.new_value_label_label, margin, 80, 40, 14);
    set_bounds!(
        ui,
        state.new_value_label_edit,
        margin + 42,
        76,
        new_label_w,
        21,
    );
    let id_x = margin + 42 + new_label_w + 4;
    set_bounds!(ui, state.new_value_id_label, id_x, 80, 22, 14);
    set_bounds!(ui, state.new_value_id_edit, id_x + 24, 76, 50, 21);
    let add_value_x = id_x + 24 + 50 + 4;
    set_bounds!(ui, state.add_value_btn, add_value_x, 76, 72, 22);
    set_bounds!(ui, state.remove_value_btn, add_value_x + 76, 76, 64, 22,);
    let values_h = ((h - 360) / 2).clamp(110, 200);
    set_bounds!(ui, state.values_grid, margin, 104, full_w, values_h);

    let flag_y = 104 + values_h + 8;
    let flag_fixed = 38 + 72 + 64 + 12;
    let flag_w = (full_w - flag_fixed - 8).clamp(60, 220);
    set_bounds!(ui, state.flag_label, margin, flag_y + 4, 36, 14);
    set_bounds!(ui, state.flag_edit, margin + 38, flag_y, flag_w, 21);
    set_bounds!(
        ui,
        state.add_flag_btn,
        margin + 38 + flag_w + 4,
        flag_y,
        72,
        22,
    );
    set_bounds!(
        ui,
        state.remove_flag_btn,
        margin + 38 + flag_w + 80,
        flag_y,
        64,
        22,
    );

    let attrs_y = flag_y + 30;
    set_bounds!(ui, state.attrs_label, margin, attrs_y, full_w, 14);
    let attrs_h = 120;
    set_bounds!(ui, state.attrs_grid, margin, attrs_y + 18, full_w, attrs_h);
    let add_y = attrs_y + 18 + attrs_h + 6;
    let attr_buttons = 68 + 4 + 64;
    let attr_fields_w = (full_w - attr_buttons - 8 - 96).clamp(120, 420);
    let attr_name_w = (attr_fields_w * 40 / 100).max(60);
    set_bounds!(ui, state.attr_name_label, margin, add_y + 4, 44, 14);
    set_bounds!(ui, state.attr_edit, margin + 46, add_y, attr_name_w, 21);
    let attr_value_x = margin + 46 + attr_name_w + 4;
    set_bounds!(ui, state.attr_value_label, attr_value_x, add_y + 4, 42, 14);
    set_bounds!(
        ui,
        state.attr_value_edit,
        attr_value_x + 44,
        add_y,
        (attr_fields_w - attr_name_w - 44).max(40),
        21,
    );
    let attr_buttons_x = margin + 46 + attr_fields_w + 4;
    set_bounds!(ui, state.add_attr_btn, attr_buttons_x, add_y, 68, 22);
    set_bounds!(
        ui,
        state.remove_attr_btn,
        attr_buttons_x + 72,
        add_y,
        64,
        22,
    );
}

fn layout_layouts(ui: &mut Ui<Msg>, state: &mut SchemaDoc, content_w: i32, h: i32) {
    let margin = 8;
    let full_w = (content_w - margin * 2).max(240);
    let combo_w = full_w.min(200);
    set_bounds!(ui, state.layout_combo, margin, 6, combo_w, 21);
    set_bounds!(
        ui,
        state.layout_summary,
        margin + combo_w + 8,
        9,
        (full_w - combo_w - 8).max(60),
        16,
    );
    let bx = margin;
    let by = 34;
    set_bounds!(ui, state.layout_up_btn, bx, by, 54, 22);
    set_bounds!(ui, state.layout_down_btn, bx + 58, by, 58, 22);
    set_bounds!(ui, state.layout_insert_btn, bx + 120, by, 58, 22);
    set_bounds!(ui, state.layout_remove_btn, bx + 182, by, 66, 22);
    let header_h = 112;
    let grid_h = (h - 90 - header_h).max(160);
    set_bounds!(ui, state.layout_grid, margin, 62, full_w, grid_h);
    let header_y = 62 + grid_h + 6;
    set_bounds!(ui, state.layout_magic_label, margin, header_y + 4, 44, 14);
    set_bounds!(
        ui,
        state.layout_header_magic_edit,
        margin + 46,
        header_y,
        110,
        21,
    );
    set_bounds!(
        ui,
        state.layout_header_add_btn,
        margin + 160,
        header_y,
        50,
        22,
    );
    set_bounds!(
        ui,
        state.layout_header_remove_btn,
        margin + 214,
        header_y,
        64,
        22,
    );
    set_bounds!(
        ui,
        state.layout_header_grid,
        margin,
        header_y + 26,
        full_w,
        (h - header_y - 30).clamp(54, 90),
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
        let inner = (fields_w - 4).max(120);
        let field_w = (inner * 38 / 100).clamp(80, 200);
        let range_w = 54.min(inner.saturating_sub(field_w + 50));
        let bytes_w = (inner - field_w - range_w).max(50);
        ui[state.sample_fields_grid].set_column_width(0, field_w);
        ui[state.sample_fields_grid].set_column_width(1, range_w);
        ui[state.sample_fields_grid].set_column_width(2, bytes_w);
        reveal_sample_field(ui, state);
    } else {
        set_bounds!(ui, state.sample_records, margin, 8, full_w, 110);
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
        ui[state.sample_fields_grid].select(Some((row, 0)));
        ui[state.sample_fields_grid].ensure_visible((row, 0));
    }
}
