//! Skill master master-detail editor and the required-spells modal (M4.7 U1).
//!
//! The top strip holds the master's own name (header) and requirements; below,
//! a large skills list sits beside a fixed detail pane for the selected row.
//! The four prerequisite spell ids live in a modal with four spell pickers,
//! applied as one composite command so undo restores all four slots at once.

use std::cell::Cell;
use std::rc::Rc;

use bevel::{
    BorderStyle, Button, ColorRole, FormId, Grid, GridColumn, Handle, Image, Label, ModalResult,
    PickList, PickRow, SpinEdit, Ui,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize, record_icon};
use eostudio_core::edit::{self, Command, FieldPath};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};

use crate::documents::DocKey;
use crate::editor::record::{self, ComputedColumn, FieldBinding, GridColumnSpec};
use crate::editor::ref_field::{self, RefField, RefPath};
use crate::msg::{EditorMsg, Msg, RefMsg};

const DETAIL_ROW_HEIGHT: i32 = 26;
const DETAIL_TOP: i32 = 20;
const DETAIL_PAD: i32 = 8;
const DETAIL_LABEL_GAP: i32 = 6;
const STAT_LABEL_WIDTH: i32 = 32;
const BUTTON_HEIGHT: i32 = 23;
const LIST_BUTTON_WIDTH: i32 = 70;
const LIST_BUTTON_GAP: i32 = 6;
const DETAIL_LEFT_MARGIN: i32 = 8;
const DETAIL_GROUP_TOP: i32 = 22;
const DETAIL_HELP: &str =
    "What a character needs before this master will teach the selected skill.";

#[derive(Debug, Clone)]
pub(crate) enum DetailControl {
    Spin(Handle<SpinEdit<Msg>>),
    Ref(RefField),
}

#[derive(Debug, Clone)]
pub(crate) struct DetailCell {
    pub(crate) field: Field,
    pub(crate) label: Handle<Label>,
    pub(crate) control: DetailControl,
}

#[derive(Debug, Clone)]
pub(crate) struct SpellOption {
    pub(crate) id: i64,
    pub(crate) key: Option<Key>,
    pub(crate) name: String,
    pub(crate) icon_key: Option<ThumbKey>,
}

#[derive(Clone)]
pub(crate) struct SkillRequirementsModal {
    pub(crate) form: FormId,
    pub(crate) pick_list: Handle<PickList<Msg>>,
    pub(crate) slot_buttons: Vec<Handle<Button<Msg>>>,
    pub(crate) draft: [i64; 4],
    pub(crate) active_slot: usize,
    pub(crate) entries: Vec<SpellOption>,
    pub(crate) slot_icon_keys: [Option<ThumbKey>; 4],
}

impl std::fmt::Debug for SkillRequirementsModal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillRequirementsModal")
            .field("form", &self.form)
            .field("draft", &self.draft)
            .field("active_slot", &self.active_slot)
            .finish()
    }
}

#[derive(Clone)]
pub struct SkillMasterUi {
    pub page_index: usize,
    pub list_group: Handle<bevel::GroupBox>,
    pub list_grid: Handle<Grid<Msg>>,
    pub list_buttons: Vec<Handle<Button<Msg>>>,
    pub detail_group: Handle<bevel::GroupBox>,
    pub detail_help: Handle<Label>,
    pub detail_top: Vec<DetailCell>,
    pub detail_stats: Vec<DetailCell>,
    pub selected_row: Rc<Cell<usize>>,
    pub bound_row: Cell<usize>,
    pub requires_button: Handle<Button<Msg>>,
    pub detail_names: Vec<String>,
    pub modal: Option<SkillRequirementsModal>,
}

impl std::fmt::Debug for SkillMasterUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillMasterUi")
            .field("page_index", &self.page_index)
            .field("selected_row", &self.selected_row.get())
            .finish()
    }
}

fn row_now(selected: &Rc<Cell<usize>>) -> usize {
    let row = selected.get();
    if row == usize::MAX { 0 } else { row }
}

fn row_from_record(record: &Record, row: usize) -> Option<Record> {
    let Some(Value::List(rows)) = record.get("skills") else {
        return None;
    };
    match rows.get(row) {
        Some(Value::Struct(skill)) => Some(skill.clone()),
        _ => None,
    }
}

fn skill_fields(schema: &Schema) -> Option<Vec<Field>> {
    let skills = schema.field("skills")?;
    let FieldType::List { item, .. } = &skills.ty else {
        return None;
    };
    let FieldType::Struct(fields) = item.as_ref() else {
        return None;
    };
    Some(
        fields
            .iter()
            .filter(|field| !field.reserved)
            .cloned()
            .collect(),
    )
}

fn skill_list_columns(item_fields: &[Field]) -> Vec<GridColumnSpec> {
    let mut columns = Vec::new();
    let by_name = |name: &str| item_fields.iter().find(|field| field.name == name).cloned();
    if let Some(field) = by_name("skill_id") {
        columns.push(GridColumnSpec {
            field: Some(field.clone()),
            label: record::field_label(&field),
            ty: field.ty.clone(),
            reference: field.reference.is_some(),
            ref_table: None,
            computed: None,
        });
    }
    if let Some(field) = by_name("level_requirement") {
        columns.push(GridColumnSpec {
            field: Some(field.clone()),
            label: "Lvl".to_owned(),
            ty: field.ty.clone(),
            reference: false,
            ref_table: None,
            computed: None,
        });
    }
    if let Some(field) = by_name("class_requirement") {
        columns.push(GridColumnSpec {
            field: Some(field.clone()),
            label: "Class".to_owned(),
            ty: field.ty.clone(),
            reference: field.reference.is_some(),
            ref_table: None,
            computed: None,
        });
    }
    if let Some(field) = by_name("price") {
        columns.push(GridColumnSpec {
            field: Some(field.clone()),
            label: "Price".to_owned(),
            ty: field.ty.clone(),
            reference: false,
            ref_table: None,
            computed: None,
        });
    }
    columns.push(GridColumnSpec {
        field: None,
        label: "Requires".to_owned(),
        ty: FieldType::String { max_length: 64 },
        reference: false,
        ref_table: None,
        computed: Some(ComputedColumn::StatRequirementsSummary),
    });
    columns.push(GridColumnSpec {
        field: None,
        label: "Req.".to_owned(),
        ty: FieldType::Int { min: 0, max: 4 },
        reference: false,
        ref_table: None,
        computed: Some(ComputedColumn::RequiredSpellCount),
    });
    columns
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    ui: &mut Ui<Msg>,
    editor: &mut record::RecordEditor,
    doc_key: &DocKey,
    project: &Project,
    schema: &Schema,
    record: &Record,
    page_index: usize,
) {
    let container = editor.tab_layouts[page_index].container;
    let skills_field = schema.field("skills").cloned();
    let fields = skill_fields(schema).unwrap_or_default();
    let rows = match record.get("skills") {
        Some(Value::List(rows)) => rows.clone(),
        _ => Vec::new(),
    };
    let has_rows = !rows.is_empty();
    let selected = Rc::new(Cell::new(if has_rows { 0 } else { usize::MAX }));

    // Skills list group and grid.
    let list_group = ui.add(
        container,
        bevel::GroupBox::new("Skills").bounds(0, 0, 400, 300),
    );
    let item_fields: Vec<Field> = schema
        .field("skills")
        .and_then(|field| match &field.ty {
            FieldType::List { item, .. } => match item.as_ref() {
                FieldType::Struct(fields) => Some(fields.clone()),
                _ => None,
            },
            _ => None,
        })
        .unwrap_or_default();
    let columns = skill_list_columns(&fields);
    let mut grid_builder = Grid::new()
        .header(true)
        .row_select(true)
        .row_resize(false)
        .indicator(false)
        .on_edit({
            let doc = doc_key.clone();
            move |row, col, text| {
                Msg::Editor(EditorMsg::Cell {
                    doc: doc.clone(),
                    path: FieldPath::new("skills"),
                    row,
                    col,
                    text,
                })
            }
        })
        .on_app_edit({
            let doc = doc_key.clone();
            move |row, col, anchor| {
                Msg::Ref(RefMsg::OpenGridPicker {
                    doc: doc.clone(),
                    path: FieldPath::new("skills"),
                    row,
                    col,
                    anchor,
                    filter: None,
                })
            }
        })
        .on_app_edit_text({
            let doc = doc_key.clone();
            move |row, col, anchor, text| {
                Msg::Ref(RefMsg::OpenGridPicker {
                    doc: doc.clone(),
                    path: FieldPath::new("skills"),
                    row,
                    col,
                    anchor,
                    filter: Some(text),
                })
            }
        })
        .on_select({
            let doc = doc_key.clone();
            move |row, _col| {
                Msg::Editor(EditorMsg::GridSelected {
                    doc: doc.clone(),
                    path: FieldPath::new("skills"),
                    row,
                })
            }
        });
    for column in &columns {
        let mut grid_column = GridColumn::new(column.label.clone()).width(90);
        if matches!(column.ty, FieldType::Int { .. }) && !column.reference {
            grid_column = grid_column.alignment(bevel::Alignment::Right);
        }
        if column.computed.is_some() {
            grid_column = grid_column.read_only();
        } else {
            grid_column = match &column.ty {
                _ if column.reference => grid_column.app_edit(),
                FieldType::Int { .. } | FieldType::String { .. } => {
                    grid_column.edit(bevel::GridEdit::Text)
                }
                _ => grid_column.read_only(),
            };
        }
        grid_builder = grid_builder.column(grid_column);
    }
    let list_grid = ui.add(list_group, grid_builder.bounds(8, 22, 380, 200));
    editor.grids.insert(
        FieldPath::new("skills"),
        record::GridBinding {
            grid: list_grid,
            path: FieldPath::new("skills"),
            schema_table: "skill_masters".to_owned(),
            item_fields: item_fields.clone(),
            columns,
            cell_icons: std::cell::RefCell::new(Vec::new()),
            parent: None,
            tab_index: page_index,
            fixed_len: None,
            summary: None,
        },
    );
    let list_path = FieldPath::new("skills");
    let list_buttons = vec![
        ui.add(
            list_group,
            Button::new("&Add")
                .bounds(0, 0, LIST_BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::AddRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                })),
        ),
        ui.add(
            list_group,
            Button::new("&Remove")
                .bounds(0, 0, LIST_BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::RemoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                })),
        ),
        ui.add(
            list_group,
            Button::new("&Up")
                .bounds(0, 0, LIST_BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                    delta: -1,
                })),
        ),
        ui.add(
            list_group,
            Button::new("&Down")
                .bounds(0, 0, LIST_BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc_key.clone(),
                    path: list_path,
                    delta: 1,
                })),
        ),
    ];

    // Detail pane group and widgets for the selected skill row.
    let detail_group = ui.add(
        container,
        bevel::GroupBox::new("Skill requirements").bounds(0, 0, 340, 300),
    );
    let detail_help = ui.add(
        detail_group,
        Label::new(DETAIL_HELP)
            .word_wrap(true)
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(DETAIL_LEFT_MARGIN, DETAIL_TOP, 300, 28),
    );
    let initial_row = row_from_record(record, 0);
    let mut detail_top = Vec::new();
    let mut detail_stats = Vec::new();
    let mut detail_names = Vec::new();
    let top_names = [
        "skill_id",
        "level_requirement",
        "class_requirement",
        "price",
    ];
    for field in &fields {
        if field.name == "skill_id"
            || matches!(field.ty, FieldType::List { .. })
            || hidden_detail_field(field)
        {
            continue;
        }
        let is_top = top_names.contains(&field.name.as_str());
        let path = FieldPath::new(format!("skills[0].{}", field.name));
        let full_label = record::field_label(field);
        let short = full_label.split_whitespace().next().unwrap_or(&full_label);
        let label_text = format!("{short}:");
        let help = field.hints.help.clone().unwrap_or_default();
        let label = ui.add(
            detail_group,
            Label::new(label_text)
                .hint(help.clone())
                .bounds(DETAIL_LEFT_MARGIN, 0, 110, 14),
        );
        let initial_value = initial_row
            .as_ref()
            .and_then(|row| row.get(&field.name))
            .cloned();
        let control = if field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }) {
            let field_name = field.name.clone();
            let selected_for_path = selected.clone();
            let ref_field = ref_field::build_ref_field_with_path(
                ui,
                detail_group,
                doc_key,
                RefPath::Dynamic(Rc::new(move || {
                    FieldPath::new(format!(
                        "skills[{}].{}",
                        row_now(&selected_for_path),
                        field_name
                    ))
                })),
                DETAIL_LEFT_MARGIN,
                0,
                200,
                help.clone(),
            );
            record::bind_field(
                editor,
                path.clone(),
                FieldBinding::Ref {
                    field: ref_field.clone(),
                },
            );
            DetailControl::Ref(ref_field)
        } else if let FieldType::Int { min, max } = &field.ty {
            let number = match initial_value {
                Some(Value::Int(number)) => number,
                Some(Value::Bool(flag)) => i64::from(flag),
                _ => 0,
            };
            let min_i32 = (*min).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let max_i32 = (*max).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let field_name = field.name.clone();
            let selected_for_path = selected.clone();
            let widget = ui.add(
                detail_group,
                SpinEdit::new()
                    .range(min_i32, max_i32)
                    .value(number.clamp(*min, *max) as i32)
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let selected = selected_for_path;
                        move |value| {
                            Msg::Editor(EditorMsg::Int {
                                doc: doc.clone(),
                                path: FieldPath::new(format!(
                                    "skills[{}].{}",
                                    row_now(&selected),
                                    field_name
                                )),
                                value: i64::from(value),
                            })
                        }
                    })
                    .bounds(0, 0, 120, 21),
            );
            record::bind_field(editor, path.clone(), FieldBinding::IntSpin { widget });
            DetailControl::Spin(widget)
        } else {
            continue;
        };
        detail_names.push(field.name.clone());
        editor.field_meta.insert(
            path.clone(),
            record::FieldMeta {
                label: record::field_label(field),
                help,
            },
        );
        editor.field_tabs.insert(path.clone(), page_index);
        let cell = DetailCell {
            field: field.clone(),
            label,
            control,
        };
        if is_top {
            detail_top.push(cell);
        } else {
            detail_stats.push(cell);
        }
    }
    let requires_button = ui.add(
        detail_group,
        Button::new("Required spells\u{2026}")
            .hint("Edit the four prerequisite spell slots")
            .bounds(DETAIL_LEFT_MARGIN, 0, 200, BUTTON_HEIGHT)
            .on_click(Msg::Editor(EditorMsg::OpenSkillRequirements {
                doc: doc_key.clone(),
                row: usize::MAX,
            })),
    );

    let _ = (project, skills_field);
    editor.skill_master = Some(SkillMasterUi {
        page_index,
        list_group,
        list_grid,
        list_buttons,
        detail_group,
        detail_help,
        detail_top,
        detail_stats,
        selected_row: selected,
        bound_row: Cell::new(0),
        requires_button,
        detail_names,
        modal: None,
    });
}

fn hidden_detail_field(field: &Field) -> bool {
    field.reserved || field.role(&Role::Id)
}

/// Sizes the six skills columns from their header captions and cell text
/// (including the reference icon and drop button). The Spell column never
/// shrinks below about twelve characters; the smaller numeric/class columns
/// stay compact, and Spell takes any spare width. If all columns cannot fit,
/// the grid keeps the full Requires text visible and scrolls horizontally for
/// the final count column.
fn fit_skill_columns(ui: &mut Ui<Msg>, grid: Handle<Grid<Msg>>, grid_width: i32) {
    if ui[grid].columns().len() != 6 {
        return;
    }
    let captions: Vec<String> = ui[grid]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    let rows = ui[grid].rows();
    let mut widths = [0i32; 6];
    let mut widest_spell_text = 0;
    let mut widest_spell_chars = 0usize;
    for (col, caption) in captions.iter().enumerate() {
        // Header text is inset 6 px left and 7 px right in the theme; add 1
        // px so the ellipsize measurement never drops a trailing glyph.
        let header_width = ui.text_size(caption, false).width + 14;
        let mut cell_width = 0;
        for row in 0..rows {
            let text = ui[grid].cell(row, col);
            if text.is_empty() {
                continue;
            }
            let text_width = ui.text_size(&text, false).width;
            if col == 0 && text_width >= widest_spell_text {
                widest_spell_text = text_width;
                widest_spell_chars = text.chars().count();
            }
            // Cells have 4 px padding each side; reference columns also
            // reserve 16+4 px for the icon and 17 px for the app-edit drop
            // button (`bevel/src/widgets/grid.rs` CELL_PADDING, IMAGE_GAP,
            // DROP_BUTTON_WIDTH).
            let decoration = if matches!(col, 0 | 2) { 8 + 20 + 17 } else { 8 };
            cell_width = cell_width.max(text_width + decoration);
        }
        widths[col] = header_width.max(cell_width);
    }
    // The Spell column fits at least about twelve characters of a typical
    // spell name, and Requires fits its longest summary ("INT 8, WIS 10").
    let spell_decoration = 8 + 20 + 17;
    let spell_min_text = if widest_spell_chars >= 2 {
        (widest_spell_text * 12 + widest_spell_chars as i32 - 1) / widest_spell_chars as i32
    } else {
        ui.text_size("nnnnnnnnnnnn", false).width
    };
    widths[0] = widths[0].max(spell_decoration + spell_min_text);
    widths[4] = widths[4].max(ui.text_size("INT 8, WIS 10", false).width + 8);
    let border = ui.theme_metrics().field_border.max(0) * 2;
    let usable = (grid_width - border).max(160);
    let fixed: i32 = widths[1..].iter().sum();
    if fixed + widths[0] <= usable {
        widths[0] = usable - fixed;
    }
    for (col, width) in widths.into_iter().enumerate() {
        if ui[grid].columns()[col].get_width() != width {
            ui[grid].set_column_width(col, width);
        }
    }
}

fn wrapped_text_height(ui: &mut Ui<Msg>, text: &str, width: i32) -> i32 {
    let space = ui.text_size(" ", false).width.max(1);
    let width = width.max(20);
    let mut lines = 1i32;
    let mut line_width = 0;
    for word in text.split_whitespace() {
        let word_width = ui.text_size(word, false).width;
        if line_width > 0 && line_width + space + word_width > width {
            lines += 1;
            line_width = 0;
        }
        if line_width > 0 {
            line_width += space;
        }
        line_width += word_width;
    }
    lines * 13
}

#[allow(clippy::too_many_arguments)]
fn layout_detail_cell(
    ui: &mut Ui<Msg>,
    editor: &mut record::RecordEditor,
    cell: &DetailCell,
    x: i32,
    y: i32,
    width: i32,
    label_width: i32,
    selected_row: usize,
) {
    ui[cell.label].set_bounds(x, y + 3, label_width, 14);
    let input_x = x + label_width + DETAIL_LABEL_GAP;
    let input_width = (width - label_width - DETAIL_LABEL_GAP).max(40);
    match &cell.control {
        DetailControl::Spin(widget) => {
            let spin_width = input_width.min(record::compact_spin_width(&cell.field));
            ui[*widget].set_bounds(input_x, y, spin_width, 21);
        }
        DetailControl::Ref(field) => {
            let path = FieldPath::new(format!("skills[{selected_row}].{}", cell.field.name));
            if let Some(FieldBinding::Ref { field: binding }) = editor.fields.get_mut(&path) {
                binding.move_to(ui, input_x, y, input_width);
            } else {
                let mut field = field.clone();
                field.move_to(ui, input_x, y, input_width);
            }
        }
    }
}

/// Reflows the master-detail content inside its no-tab page.
pub(crate) fn layout(
    ui: &mut Ui<Msg>,
    editor: &mut record::RecordEditor,
    content_width: i32,
    max_tab_height: i32,
) {
    let Some(sm) = editor.skill_master.as_ref() else {
        return;
    };
    let page_index = sm.page_index;
    let container = editor
        .tab_layouts
        .get(page_index)
        .map(|tab| tab.container)
        .unwrap_or(editor.root);
    let list_group = sm.list_group;
    let list_grid = sm.list_grid;
    let list_buttons = sm.list_buttons.clone();
    let detail_group = sm.detail_group;
    let detail_help = sm.detail_help;
    let detail_top = sm.detail_top.clone();
    let detail_stats = sm.detail_stats.clone();
    let requires_button = sm.requires_button;
    let used_by = editor
        .tab_layouts
        .get(page_index)
        .and_then(|tab| tab.used_by.clone());
    let selected_row = if sm.selected_row.get() == usize::MAX {
        0
    } else {
        sm.selected_row.get()
    };

    let available_width = (content_width - 2 * record::TAB_MARGIN).max(200);
    let footer_height = if editor.used_by_expanded.get() {
        30 + 104 + 6
    } else {
        30
    };
    let body_top = 4;
    let column_gap = 12;
    // Keep the detail pane at least 240 px wide (its three-column stat
    // rows) and give the skills list the remaining width.
    let right_width = ((available_width - column_gap) * 36 / 100).max(240);
    let left_width = (available_width - right_width - column_gap).max(280);
    let body_height = (max_tab_height - body_top - footer_height - 8).max(100);
    let footer_y = body_top + body_height + 4;
    let container_height = footer_y + footer_height + record::TAB_BOTTOM;
    ui[container].set_bounds(0, 0, content_width, container_height);
    if let Some(used_by) = &used_by {
        ui[used_by.panel].set_bounds(record::TAB_MARGIN, footer_y, available_width, footer_height);
        let toggle_width = record::used_by_button_width(ui, used_by.button);
        ui[used_by.button].set_bounds(8, 4, toggle_width, 21);
        ui[used_by.scroll].set_bounds(8, 30, (available_width - 16).max(40), 104);
    }
    ui[list_group].set_bounds(record::TAB_MARGIN, body_top, left_width, body_height);
    ui[detail_group].set_bounds(
        record::TAB_MARGIN + left_width + column_gap,
        body_top,
        right_width,
        body_height,
    );

    let buttons_y = body_height - DETAIL_PAD - BUTTON_HEIGHT;
    let grid_height = (buttons_y - DETAIL_GROUP_TOP - 6).max(80);
    let grid_width = (left_width - 2 * DETAIL_LEFT_MARGIN).max(80);
    ui[list_grid].set_bounds(
        DETAIL_LEFT_MARGIN,
        DETAIL_GROUP_TOP,
        grid_width,
        grid_height,
    );
    fit_skill_columns(ui, list_grid, grid_width);
    for (index, button) in list_buttons.iter().enumerate() {
        ui[*button].set_bounds(
            DETAIL_LEFT_MARGIN + index as i32 * (LIST_BUTTON_WIDTH + LIST_BUTTON_GAP),
            buttons_y,
            LIST_BUTTON_WIDTH,
            21,
        );
    }

    let inner_width = (right_width - 2 * DETAIL_LEFT_MARGIN).max(80);
    let label_width = detail_top
        .iter()
        .map(|cell| ui.text_size(ui[cell.label].caption(), false).width + 2)
        .max()
        .unwrap_or(70)
        .max(58);
    let help_height = wrapped_text_height(ui, DETAIL_HELP, inner_width);
    ui[detail_help].set_bounds(DETAIL_LEFT_MARGIN, DETAIL_TOP, inner_width, help_height);
    let mut y = DETAIL_TOP + help_height + 4;
    let find_top = |name: &str| detail_top.iter().find(|cell| cell.field.name == name);
    if let Some(cell) = find_top("skill_id") {
        layout_detail_cell(
            ui,
            editor,
            cell,
            DETAIL_LEFT_MARGIN,
            y,
            inner_width,
            label_width,
            selected_row,
        );
        y += DETAIL_ROW_HEIGHT;
    }
    let half_gap = 8;
    let half_width = ((inner_width - half_gap) / 2).max(60);
    if let Some(cell) = find_top("level_requirement") {
        layout_detail_cell(
            ui,
            editor,
            cell,
            DETAIL_LEFT_MARGIN,
            y,
            half_width,
            label_width,
            selected_row,
        );
    }
    if let Some(cell) = find_top("price") {
        layout_detail_cell(
            ui,
            editor,
            cell,
            DETAIL_LEFT_MARGIN + half_width + half_gap,
            y,
            half_width,
            label_width,
            selected_row,
        );
    }
    if find_top("level_requirement").is_some() || find_top("price").is_some() {
        y += DETAIL_ROW_HEIGHT;
    }
    if let Some(cell) = find_top("class_requirement") {
        layout_detail_cell(
            ui,
            editor,
            cell,
            DETAIL_LEFT_MARGIN,
            y,
            inner_width,
            label_width,
            selected_row,
        );
        y += DETAIL_ROW_HEIGHT;
    }
    // Any other top field (unexpected schema) follows in sequence.
    for cell in &detail_top {
        if [
            "skill_id",
            "level_requirement",
            "price",
            "class_requirement",
        ]
        .contains(&cell.field.name.as_str())
        {
            continue;
        }
        layout_detail_cell(
            ui,
            editor,
            cell,
            DETAIL_LEFT_MARGIN,
            y,
            inner_width,
            label_width,
            selected_row,
        );
        y += DETAIL_ROW_HEIGHT;
    }
    if !detail_stats.is_empty() {
        let stat_gap = 8;
        let stat_cols = 3i32;
        let stat_width = ((inner_width - stat_gap * (stat_cols - 1)) / stat_cols).max(70);
        for (index, cell) in detail_stats.iter().enumerate() {
            let col = index as i32 % stat_cols;
            let row = index as i32 / stat_cols;
            let x = DETAIL_LEFT_MARGIN + col * (stat_width + stat_gap);
            let cell_y = y + row * DETAIL_ROW_HEIGHT;
            ui[cell.label].set_bounds(x, cell_y + 3, STAT_LABEL_WIDTH, 14);
            let input_x = x + STAT_LABEL_WIDTH + 2;
            let input_width = (stat_width - STAT_LABEL_WIDTH - 2).max(36);
            match &cell.control {
                DetailControl::Spin(widget) => {
                    let spin_width = input_width.min(record::compact_spin_width(&cell.field));
                    ui[*widget].set_bounds(input_x, cell_y, spin_width, 21);
                }
                DetailControl::Ref(field) => {
                    let path =
                        FieldPath::new(format!("skills[{selected_row}].{}", cell.field.name));
                    if let Some(FieldBinding::Ref { field: binding }) = editor.fields.get_mut(&path)
                    {
                        binding.move_to(ui, input_x, cell_y, input_width);
                    } else {
                        let mut field = field.clone();
                        field.move_to(ui, input_x, cell_y, input_width);
                    }
                }
            }
        }
        let stat_rows = detail_stats.len().div_ceil(3) as i32;
        y += stat_rows * DETAIL_ROW_HEIGHT + 4;
    }
    let button_width = inner_width.clamp(120, 240);
    ui[requires_button].set_bounds(DETAIL_LEFT_MARGIN, y + 4, button_width, BUTTON_HEIGHT);
    let _ = page_index;
}

/// Moves the detail field bindings from the previously bound row to `row`.
pub(crate) fn select_row(editor: &mut record::RecordEditor, row: usize) {
    let Some(sm) = editor.skill_master.as_ref() else {
        return;
    };
    let selected = sm.selected_row.clone();
    let old_row = sm.bound_row.get();
    let names = sm.detail_names.clone();
    selected.set(row);
    if row == usize::MAX || row == old_row {
        return;
    }
    for name in names {
        let old = FieldPath::new(format!("skills[{old_row}].{name}"));
        let new = FieldPath::new(format!("skills[{row}].{name}"));
        if let Some(binding) = editor.fields.remove(&old) {
            editor.fields.insert(new.clone(), binding);
        }
        if let Some(meta) = editor.field_meta.remove(&old) {
            editor.field_meta.insert(new.clone(), meta);
        }
        editor.hints.remove(&old);
        if let Some(tab) = editor.field_tabs.remove(&old) {
            editor.field_tabs.insert(new.clone(), tab);
        }
        for path in &mut editor.field_order {
            if path == &old {
                *path = new.clone();
            }
        }
    }
    if let Some(sm) = editor.skill_master.as_ref() {
        sm.bound_row.set(row);
    }
}

/// Synchronises the selected skill row from the list grid's caret.
pub(crate) fn sync_from_grid(ui: &mut Ui<Msg>, editor: &mut record::RecordEditor) {
    let row = editor
        .grids
        .get(&FieldPath::new("skills"))
        .and_then(|grid| {
            ui[grid.grid]
                .caret()
                .map(|(row, _)| row)
                .or_else(|| ui[grid.grid].selection().map(|((row, _), _)| row))
        });
    if let Some(row) = row
        && !matches!(row, usize::MAX)
        && editor
            .skill_master
            .as_ref()
            .is_some_and(|sm| sm.selected_row.get() != row)
    {
        select_row(editor, row);
    }
}

/// Updates the detail pane's required-spells count and enabled state.
pub(crate) fn refresh_ui(ui: &mut Ui<Msg>, editor: &record::RecordEditor, project: &Project) {
    let Some(sm) = editor.skill_master.as_ref() else {
        return;
    };
    let selected = sm.selected_row.get();
    let row = if selected == usize::MAX {
        None
    } else {
        edit::value_at(
            project,
            &editor.target,
            &FieldPath::new(format!("skills[{selected}]")),
        )
        .ok()
        .and_then(|value| match value {
            Value::Struct(record) => Some(record),
            _ => None,
        })
    };
    let count = row.as_ref().map_or(0, count_required_spells);
    let enabled = selected != usize::MAX && row.is_some();
    ui[sm.requires_button].set_caption(format!("Required spells\u{2026} ({count})"));
    ui[sm.requires_button].set_enabled(enabled);
    for cell in sm.detail_top.iter().chain(sm.detail_stats.iter()) {
        match &cell.control {
            DetailControl::Spin(widget) => ui[*widget].set_enabled(enabled),
            DetailControl::Ref(field) => {
                ui[field.focus].set_enabled(enabled);
                ui[field.drop].set_enabled(enabled);
                ui[field.link].set_enabled(enabled);
            }
        }
    }
    if let Some(rect) = ui.widget_rect(sm.list_grid) {
        let grid = sm.list_grid;
        fit_skill_columns(ui, grid, rect.width);
    }
}

fn count_required_spells(record: &Record) -> usize {
    let Some(Value::List(items)) = record.get("skill_requirements") else {
        return 0;
    };
    items
        .iter()
        .filter(|item| match item {
            Value::Int(value) => *value != 0,
            Value::Ref(RefValue::None) => false,
            Value::Ref(_) => true,
            _ => false,
        })
        .count()
}

/// Updates modal slot button icons when a thumbnail arrives.
pub(crate) fn apply_thumb_ready(
    ui: &mut Ui<Msg>,
    editor: &record::RecordEditor,
    key: &ThumbKey,
    image: &Image,
) {
    let Some(sm) = editor.skill_master.as_ref() else {
        return;
    };
    let Some(modal) = sm.modal.as_ref() else {
        return;
    };
    for (slot, button) in modal.slot_buttons.iter().enumerate() {
        if modal.slot_icon_keys.get(slot).and_then(|key| key.as_ref()) == Some(key) {
            ui[*button].set_image(Some(image.clone()));
        }
    }
}

fn dialog_chrome(ui: &Ui<Msg>) -> (i32, i32) {
    let metrics = ui.theme_metrics();
    let border = metrics.fixed_border_width.max(0);
    let caption = if metrics.fixed_caption_height > 0 {
        metrics.fixed_caption_height
    } else {
        metrics.caption_height
    };
    (2 * border, 2 * border + caption + 1)
}

fn spell_name(project: &Project, key: &Key, record: &Record) -> String {
    if let Some(schema) = project.schema("spells")
        && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
        && let Some(Value::Str(name)) = record.get(&field.name)
        && !name.trim().is_empty()
    {
        return name.clone();
    }
    key.as_str().to_owned()
}

fn spell_options(project: &Project) -> Vec<SpellOption> {
    let mut options = vec![SpellOption {
        id: 0,
        key: None,
        name: "(none)".to_owned(),
        icon_key: None,
    }];
    let Some(records) = project.tables.get("spells") else {
        return options;
    };
    let mut rows: Vec<(u32, Key)> = if let Some(lock) = project.lock.table("spells") {
        lock.iter_by_id()
            .map(|(id, key)| (id, key.clone()))
            .collect()
    } else {
        records
            .keys()
            .enumerate()
            .map(|(i, key)| (i as u32 + 1, key.clone()))
            .collect()
    };
    rows.sort_by_key(|(id, _)| *id);
    for (id, key) in rows {
        let Some(record) = records.get(&key) else {
            continue;
        };
        let icon_key = record_icon(project, "spells", record).map(|mut icon| {
            icon.size = ThumbSize::Small16;
            icon
        });
        options.push(SpellOption {
            id: i64::from(id),
            key: Some(key.clone()),
            name: spell_name(project, &key, record),
            icon_key,
        });
    }
    options
}

fn image_for_icon(
    icon_key: Option<&ThumbKey>,
    thumbs: Option<&ThumbService>,
    fallback: &Image,
) -> Image {
    match (icon_key, thumbs) {
        (Some(key), Some(service)) => service
            .request(key.clone())
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn open_requirements_modal(
    ui: &mut Ui<Msg>,
    owner: FormId,
    editor: &mut record::RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
    doc: &DocKey,
    row: usize,
) -> bool {
    let Some(sm) = editor.skill_master.as_mut() else {
        return false;
    };
    if sm.modal.is_some() {
        return false;
    }
    let target = editor.target.clone();
    let path = FieldPath::new(format!("skills[{row}].skill_requirements"));
    let mut draft = [0i64; 4];
    if let Ok(Value::List(values)) = edit::value_at(project, &target, &path) {
        for (slot, value) in values.iter().take(4).enumerate() {
            draft[slot] = match value {
                Value::Int(number) => *number,
                Value::Ref(RefValue::Dangling(id)) => i64::from(*id),
                _ => 0,
            };
        }
    }
    let entries = spell_options(project);
    let fallback = table_icon("spells");
    let (chrome_w, chrome_h) = dialog_chrome(ui);
    let dialog_width = 560;
    let dialog_height = 336;
    let client_width = dialog_width - chrome_w;
    let client_height = dialog_height - chrome_h;
    let mut form = ui
        .form()
        .caption("Required spells")
        .size(dialog_width, dialog_height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result({
            let doc = doc.clone();
            move |result| {
                Msg::Editor(EditorMsg::SkillRequirementsResult {
                    doc: doc.clone(),
                    row,
                    result,
                })
            }
        });
    let form_id = form.id();
    form.add(
        Label::new("Choose up to four prerequisite spells; each empty slot is ignored.")
            .show_accel_char(false)
            .bounds(16, 14, client_width - 32, 14),
    );
    let pick_list = form.add(
        PickList::new()
            .visible_rows(10)
            .width(380)
            .on_pick({
                let doc = doc.clone();
                move |index| {
                    Msg::Editor(EditorMsg::SkillRequirementPicked {
                        doc: doc.clone(),
                        index,
                    })
                }
            })
            .on_cancel({
                let doc = doc.clone();
                Msg::Editor(EditorMsg::SkillRequirementPickCancelled { doc })
            }),
    );
    let mut slot_buttons = Vec::with_capacity(4);
    let mut slot_icon_keys: [Option<ThumbKey>; 4] = [None, None, None, None];
    for slot in 0..4 {
        let y = 42 + slot as i32 * 34;
        form.add(
            Label::new(format!("Slot {}:", slot + 1))
                .show_accel_char(false)
                .bounds(16, y + 6, 52, 14),
        );
        let option = entries.iter().find(|option| option.id == draft[slot]);
        let icon_key = option.and_then(|option| option.icon_key.clone());
        slot_icon_keys[slot] = icon_key.clone();
        let image = image_for_icon(icon_key.as_ref(), thumbs, &fallback);
        let caption = option
            .map(|option| option.name.clone())
            .unwrap_or_else(|| "Missing spell".to_owned());
        let button = form.add(
            Button::new(caption)
                .image(image)
                .bounds(72, y, client_width - 88, 25)
                .on_click(Msg::Editor(EditorMsg::SkillRequirementPick {
                    doc: doc.clone(),
                    slot,
                })),
        );
        slot_buttons.push(button);
    }
    let buttons_y = client_height - 12 - BUTTON_HEIGHT;
    let cancel_x = client_width - 16 - 80;
    let ok_x = cancel_x - 8 - 80;
    form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(ok_x, buttons_y, 80, BUTTON_HEIGHT),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(cancel_x, buttons_y, 80, BUTTON_HEIGHT),
    );
    sm.modal = Some(SkillRequirementsModal {
        form: form_id,
        pick_list,
        slot_buttons,
        draft,
        active_slot: 0,
        entries,
        slot_icon_keys,
    });
    true
}

pub(crate) fn open_modal_pick(
    ui: &mut Ui<Msg>,
    editor: &mut record::RecordEditor,
    thumbs: Option<&ThumbService>,
    slot: usize,
) {
    let Some(sm) = editor.skill_master.as_mut() else {
        return;
    };
    let Some(modal) = sm.modal.as_mut() else {
        return;
    };
    if slot >= 4 {
        return;
    }
    modal.active_slot = slot;
    let fallback = table_icon("spells");
    let rows: Vec<PickRow> = modal
        .entries
        .iter()
        .map(|option| {
            let mut row = PickRow::new(option.name.clone());
            if let Some(key) = &option.key {
                row = row.detail(key.as_str());
            }
            let image = image_for_icon(option.icon_key.as_ref(), thumbs, &fallback);
            row.image(image)
        })
        .collect();
    let pick = modal.pick_list;
    let button = modal.slot_buttons.get(slot).copied();
    ui[pick].set_rows(rows);
    if let Some(button) = button {
        // Anchor the popup directly to the slot button in the modal's own
        // client coordinates. `widget_rect` is window-relative while the
        // modal's window sits at a non-zero desktop origin, so subtracting
        // `form_client_origin` placed the list at the main window's top-left.
        ui.open_pick_list_below(pick, button);
    }
}

pub(crate) fn pick_modal_slot(
    ui: &mut Ui<Msg>,
    editor: &mut record::RecordEditor,
    thumbs: Option<&ThumbService>,
    index: usize,
) {
    let Some(sm) = editor.skill_master.as_mut() else {
        return;
    };
    let Some(modal) = sm.modal.as_mut() else {
        return;
    };
    let Some(option) = modal.entries.get(index).cloned() else {
        return;
    };
    let slot = modal.active_slot.min(3);
    modal.draft[slot] = option.id;
    modal.slot_icon_keys[slot] = option.icon_key.clone();
    if let Some(button) = modal.slot_buttons.get(slot).copied() {
        let fallback = table_icon("spells");
        let image = image_for_icon(option.icon_key.as_ref(), thumbs, &fallback);
        ui[button].set_caption(option.name.clone());
        ui[button].set_image(Some(image));
    }
    ui.close_pick_list(modal.pick_list);
}

pub(crate) fn cancel_modal_pick(ui: &mut Ui<Msg>, editor: &record::RecordEditor) {
    let Some(sm) = editor.skill_master.as_ref() else {
        return;
    };
    if let Some(modal) = sm.modal.as_ref() {
        ui.close_pick_list(modal.pick_list);
    }
}

/// Closes the modal and returns the single composite edit to apply on OK.
pub(crate) fn finish_requirements_modal(
    ui: &mut Ui<Msg>,
    editor: &mut record::RecordEditor,
    project: &Project,
    row: usize,
    result: ModalResult,
) -> Option<Command> {
    let sm = editor.skill_master.as_mut()?;
    let modal = sm.modal.take()?;
    ui.close(modal.form);
    if result != ModalResult::Ok {
        return None;
    }
    let target = editor.target.clone();
    let mut commands = Vec::new();
    for (slot, new_value) in modal.draft.iter().enumerate() {
        let path = FieldPath::new(format!("skills[{row}].skill_requirements[{slot}]"));
        let old = match edit::value_at(project, &target, &path) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let new = Value::Int(*new_value);
        if old != new {
            commands.push(Command::SetValue {
                target: target.clone(),
                path,
                old,
                new,
            });
        }
    }
    if commands.is_empty() {
        None
    } else if commands.len() == 1 {
        commands.pop()
    } else {
        Some(Command::Composite(commands))
    }
}
