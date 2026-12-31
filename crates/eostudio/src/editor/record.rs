//! The generated record form (M3 A4, M4.5 F5).
//!
//! A record schema drives a header strip (the preview, the record's name/key
//! identity fields and the Record panel's "Referenced by (N)" list), a tab
//! control with one tab per schema group or list field, and a property-grid
//! style help pane at the bottom. Within a tab, scalar fields flow in one or
//! two columns depending on the editor width. Each field gets a widget by value
//! type: spin/text edit for ints, edit with max length for strings, check box
//! for bools, combo for enums, a read-only reference stub with a "Go to" button
//! for refs, and a grid with row buttons for list of structs. Numeric and
//! string fields keep their exact encoding range or maximum length in their
//! tooltip and the bottom help strip (never as inline row clutter). Reserved
//! fields are hidden. Attached tables (drops, talk) get
//! their own tabs.
//!
//! Reference cells in list grids are app-driven (`GridEdit::App`): F2, Enter,
//! a double-click, the drop button or typing opens the shared `RecordPicker`
//! at the cell rectangle, pre-filtered while typing. F12 on a focused reference
//! cell is "Go to definition": it opens the referenced record. Grids use
//! spreadsheet entry mode (Tab/Shift+Tab move cells, Enter commits and moves
//! down, Tab past the last cell or Down on the last row adds a row) and
//! Alt+Up/Down move the selected rows.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use bevel::{
    Align, Alignment, Anchors, Bevel, BorderStyle, Button, Canvas, CheckBox, ColorRole, Column,
    ComboBox, ComboStyle, Edit, FormId, Grid, GridColumn, GridEdit, GroupBox, Handle, Image,
    ImageList, Label, LinkLabel, ListItem, ListView, ListViewStyle, ModalResult, PageControl,
    Panel, Parent, Point, Rect, ScrollBox, SpinEdit, TabControl, TabSheet, TextColor, Ui, Widget,
    WidgetId,
};
use eostudio::thumbs::{ThumbKey, ThumbService, ThumbSize, fit_image_height, record_icon};
use eostudio_core::drops::{self, DropRule, DropSimulation};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::gfx_ids;
use eostudio_core::index::{RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldPresentation, FieldRef, FieldType, Role, Schema};
use eostudio_render::effects::record_icon_bitmap;
use eostudio_render::{BitmapSource, effect_timing_with};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::associations;
use crate::editor::coord_picker::{self, CoordAxis, CoordAxisKind, CoordBinding};
use crate::editor::preview::{self, RecordPreview};
use crate::editor::ref_field::{self, RefField, RefPath};
use crate::editor::stat_curve::{self, StatCurve};
use crate::msg::{EditorMsg, Msg, RefMsg};

pub(crate) const GROUP_X: i32 = 8;
pub(crate) const GROUP_WIDTH: i32 = 624;

pub const PREVIEW_HOST_WIDTH: i32 = preview::ITEM_PREVIEW_GROUP_WIDTH + 2 * GROUP_X;
const MIN_RECORD_WIDTH: i32 = 280;
const HEADER_RIGHT_MARGIN: i32 = 8;
const FALLBACK_WIDTH: i32 = 850;
pub(crate) const TAB_MARGIN: i32 = 8;
pub(crate) const TAB_CONTENT_TOP: i32 = 9;
pub(crate) const TAB_BOTTOM: i32 = 4;
pub(crate) const COLUMN_GAP: i32 = 12;
const HEADER_COLUMN_GAP: i32 = 8;
const FIELD_GAP: i32 = 6;
const ROW_HEIGHT: i32 = 26;
const LABEL_WIDTH: i32 = 140;
const INPUT_MAX_WIDTH: i32 = 300;
/// Text fields keep growing with the available column width (M4.7 finding 9);
/// pickers and combos grow more modestly.
const STRING_INPUT_MAX_WIDTH: i32 = 600;
/// A string field in the packed header row grows up to this width when there
/// is room (names go up to about 25 letters).
const HEADER_STRING_INPUT_MAX_WIDTH: i32 = 220;
const CHOICE_INPUT_MAX_WIDTH: i32 = 420;
const MIN_INPUT_WIDTH: i32 = 120;
const UNIT_WIDTH: i32 = 42;
const HINT_WIDTH: i32 = 128;
/// Width of the "Simulate drops" button under a drop grid summary.
const SIMULATE_BUTTON_WIDTH: i32 = 112;
const BUTTON_WIDTH: i32 = 70;
const BUTTON_GAP: i32 = 8;
const BUTTON_COLUMN: i32 = BUTTON_WIDTH + BUTTON_GAP;
const HELP_STRIP_HEIGHT: i32 = 32;
const HELP_COLLAPSED_HEIGHT: i32 = 20;
const SPIN_MIN_WIDTH: i32 = 80;
const SPIN_MAX_WIDTH: i32 = 110;
const CHECKBOX_INPUT_WIDTH: i32 = 17;
/// Floor for the compact preview header stack rule so it still stacks at a
/// 900 px window width and sits beside the Record group at 1100 px (R1 rule).
const PREVIEW_STACK_MIN_WIDTH: i32 = 730;
const GRAPHIC_BUTTON_MIN_WIDTH: i32 = 32;
const GRAPHIC_BUTTON_MAX_WIDTH: i32 = 180;
const GRAPHIC_BUTTON_PADDING: i32 = 12;
const GRAPHIC_BUTTON_HEIGHT: i32 = 34;
const GRAPHIC_BROWSE_WIDTH: i32 = 22;
const GRAPHIC_ROW_HEIGHT: i32 = 38;
const GRAPHIC_THUMBNAIL_MAX_HEIGHT: u32 = 30;
const NESTED_GRID_HEIGHT: i32 = 140;
const SECTION_TOP: i32 = 22;
const SECTION_BOTTOM: i32 = 8;
const SECTION_COLUMN_MIN_WIDTH: i32 = 620;
/// Header references list: heading, 20 px link rows, 4 rows minimum and
/// 5 rows maximum. It lives inside the Record group and grows with the
/// header's available height instead of pushing the tabs down.
const REFERENCES_HEADING_HEIGHT: i32 = 14;
const REFERENCES_LIST_TOP: i32 = 17;
const REFERENCES_ATTACH_HEIGHT: i32 = 21;
const REFERENCES_ROW_HEIGHT: i32 = 20;
const REFERENCES_GROUP_HEADING_HEIGHT: i32 = 16;
const REFERENCES_MAX_LIST_HEIGHT: i32 = 104;
const REFERENCES_MAX_HEIGHT: i32 = REFERENCES_LIST_TOP + REFERENCES_MAX_LIST_HEIGHT;
/// Smallest references panel: the heading plus one compact status line.
const REFERENCES_MIN_PANEL_HEIGHT: i32 = 35;
const REFERENCES_GAP: i32 = 12;
const REFERENCES_HEADER_Y: i32 = 17;
const REFERENCES_HEADER_PAD_BOTTOM: i32 = 8;
const LINK_WIDTH: i32 = 86;
const HEADER_FIELDS_Y: i32 = 18;
const HEADER_FIELDS_Y_STACKED: i32 = 18;
const HEADER_PAD_BOTTOM: i32 = 8;
const HEADER_PAD_BOTTOM_STACKED: i32 = 6;
const FIELD_X: i32 = 8;
const FOCUS_MARGIN: i32 = 8;

/// The widget bound to one generated form field.
#[derive(Debug, Clone)]
pub enum FieldBinding {
    IntSpin {
        widget: Handle<SpinEdit<Msg>>,
    },
    IntEdit {
        widget: Handle<Edit<Msg>>,
    },
    Str {
        widget: Handle<Edit<Msg>>,
    },
    Bool {
        widget: Handle<CheckBox<Msg>>,
    },
    /// An integer field with the `widget = "checkbox"` hint: checked for any
    /// non-zero value, writing 1 or 0 only when toggled.
    Checkbox {
        widget: Handle<CheckBox<Msg>>,
    },
    Enum {
        widget: Handle<ComboBox<Msg>>,
        schema_table: String,
        enum_name: String,
    },
    /// An int field with `widget = "choice"` and `labels`: combo index equals value.
    Choice {
        widget: Handle<ComboBox<Msg>>,
        labels: Vec<String>,
    },
    Ref {
        field: RefField,
    },
}

/// One step from an outer list row value to a cell's stored value. A normal
/// struct field is one `Field` step; a fixed-slot nested list cell adds the
/// nested field, the slot index and the inner field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowPathStep {
    Field(String),
    Index(usize),
}

impl RowPathStep {
    fn append_to(&self, path: FieldPath) -> FieldPath {
        match self {
            Self::Field(name) => path.field(name),
            Self::Index(index) => path.index(*index),
        }
    }
}

/// Coupling metadata for a column that edits one slot of a short fixed nested
/// list inside an outer list row (for example a craft ingredient slot).
#[derive(Debug, Clone)]
pub struct SlotColumn {
    /// Path from the outer row to the nested list field and slot, e.g.
    /// `ingredients[2]`.
    pub prefix: Vec<RowPathStep>,
    /// The slot's reference field, when it has one.
    pub item_field: Option<Field>,
    /// The slot's amount field, when it has one.
    pub amount_field: Option<Field>,
    /// Every simple field of the slot (used to resolve schema presentation).
    pub scope_fields: Vec<Field>,
    /// Whether this column edits the reference field of the slot.
    pub is_item: bool,
    /// Whether this column edits the amount field of the slot.
    pub is_amount: bool,
}

impl SlotColumn {
    /// Path from the outer row to the slot's reference field.
    pub fn item_path(&self) -> Option<Vec<RowPathStep>> {
        let field = self.item_field.as_ref()?;
        let mut path = self.prefix.clone();
        path.push(RowPathStep::Field(field.name.clone()));
        Some(path)
    }

    /// Path from the outer row to the slot's amount field.
    pub fn amount_path(&self) -> Option<Vec<RowPathStep>> {
        let field = self.amount_field.as_ref()?;
        let mut path = self.prefix.clone();
        path.push(RowPathStep::Field(field.name.clone()));
        Some(path)
    }
}

/// One column of a generated list grid.
#[derive(Debug, Clone)]
pub struct GridColumnSpec {
    /// The schema field, or `None` for a list of primitives or a computed column.
    pub field: Option<Field>,
    pub label: String,
    pub ty: FieldType,
    pub reference: bool,
    /// Target table for a primitive list element reference column.
    pub ref_table: Option<String>,
    /// A primitive list element column holding quest NPC behaviour ids.
    pub quest_behavior: bool,
    /// A computed, read-only hint column (for example drop chance as a percentage).
    pub computed: Option<ComputedColumn>,
    /// Path from an outer list row value to this cell's stored value. Empty for
    /// a primitive list element (the row value itself), `[Field(name)]` for a
    /// struct field, and a slot path for a fixed-slot nested list cell.
    pub row_path: Vec<RowPathStep>,
    /// Slot metadata when this column edits a fixed-slot nested list.
    pub slot: Option<SlotColumn>,
}

impl GridColumnSpec {
    /// The full field path of this cell for outer list row `row`.
    pub(crate) fn cell_path(&self, list_path: &FieldPath, row: usize) -> FieldPath {
        let mut path = list_path.index(row);
        for step in &self.row_path {
            path = step.append_to(path);
        }
        path
    }

    /// The stored value of this cell inside one outer list row value.
    pub(crate) fn row_value<'a>(&self, row: &'a Value) -> Option<&'a Value> {
        row_value_at(row, &self.row_path)
    }

    /// The struct value containing this cell (the outer row for a normal
    /// column, the slot struct for a slot column).
    pub(crate) fn owner_record<'a>(&self, row: &'a Value) -> Option<&'a Record> {
        let parent = match self.row_path.split_last() {
            Some((RowPathStep::Field(_), prefix)) => row_value_at(row, prefix)?,
            Some((RowPathStep::Index(_), _)) | None => row,
        };
        match parent {
            Value::Struct(record) => Some(record),
            _ => None,
        }
    }

    /// Schema fields in scope for a reference lookup on this cell.
    pub(crate) fn scope_fields<'a>(&'a self, item_fields: &'a [Field]) -> &'a [Field] {
        match &self.slot {
            Some(slot) => &slot.scope_fields,
            None => item_fields,
        }
    }
}

/// Builds a full list-row field path from relative row steps.
pub(crate) fn path_for_row_steps(
    list_path: &FieldPath,
    row: usize,
    steps: &[RowPathStep],
) -> FieldPath {
    let mut path = list_path.index(row);
    for step in steps {
        path = step.append_to(path);
    }
    path
}

/// Reads a value inside a row value by relative index/field steps.
pub(crate) fn row_value_at<'a>(value: &'a Value, steps: &[RowPathStep]) -> Option<&'a Value> {
    let mut current = value;
    for step in steps {
        match step {
            RowPathStep::Field(name) => match current {
                Value::Struct(record) => current = record.get(name)?,
                _ => return None,
            },
            RowPathStep::Index(index) => match current {
                Value::List(items) => current = items.get(*index)?,
                _ => return None,
            },
        }
    }
    Some(current)
}

/// Writes a value inside a mutable row value by relative index/field steps.
/// Returns false when the path does not exist.
pub(crate) fn set_row_value_at(value: &mut Value, steps: &[RowPathStep], new_value: Value) -> bool {
    let Some((last, prefix)) = steps.split_last() else {
        *value = new_value;
        return true;
    };
    let mut current = value;
    for step in prefix {
        match step {
            RowPathStep::Field(name) => match current {
                Value::Struct(record) => {
                    let Some(next) = record.get_mut(name) else {
                        return false;
                    };
                    current = next;
                }
                _ => return false,
            },
            RowPathStep::Index(index) => match current {
                Value::List(items) => {
                    let Some(next) = items.get_mut(*index) else {
                        return false;
                    };
                    current = next;
                }
                _ => return false,
            },
        }
    }
    match (last, current) {
        (RowPathStep::Field(name), Value::Struct(record)) => {
            record.insert(name.clone(), new_value);
            true
        }
        (RowPathStep::Index(index), Value::List(items)) => {
            let Some(slot) = items.get_mut(*index) else {
                return false;
            };
            *slot = new_value;
            true
        }
        _ => false,
    }
}

/// A generic computed grid column keyed by schema information, never by widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputedColumn {
    /// The percentage chance represented by a schema field with the `drop_rate` role.
    DropRatePercent { field: String },
    /// The simulated percentage from the last "Simulate drops" run on this grid.
    SimulatedDropPercent,
    /// Readable summary of a nested list of structs (`3x Wolf Fur, 1x ...`).
    NestedListSummary {
        field: String,
        reference_field: String,
        amount_field: Option<String>,
        target_table: String,
    },
    /// Short non-zero stat requirement summary (`STR 10, INT 5`) from the
    /// fields carrying `stats.*` roles.
    StatRequirementsSummary,
    /// Number of non-zero slots in the fixed list of primitive references
    /// named by `field`.
    RefListCount { field: String },
}

/// The outer grid a nested list grid belongs to.
#[derive(Debug, Clone)]
pub struct NestedListBinding {
    pub outer_path: FieldPath,
    pub field_name: String,
    /// Human label of the inner list field, e.g. `Ingredients`.
    pub list_label: String,
    /// Selected outer row shared with the grid's dynamic path callbacks;
    /// `usize::MAX` means no row is selected.
    pub row: Rc<Cell<usize>>,
    pub outer_caption_field: Option<Field>,
    pub label: Handle<Label>,
    /// Fixed-size lists have no Add/Remove/Up/Down buttons.
    pub add: Option<Handle<Button<Msg>>>,
    pub remove: Option<Handle<Button<Msg>>>,
    pub up: Option<Handle<Button<Msg>>>,
    pub down: Option<Handle<Button<Msg>>>,
}

/// The grid bound to one list field.
#[derive(Debug, Clone)]
pub(crate) struct GridBinding {
    pub grid: Handle<Grid<Msg>>,
    pub path: FieldPath,
    pub schema_table: String,
    pub item_fields: Vec<Field>,
    pub columns: Vec<GridColumnSpec>,
    /// Column keys the user has set a width for (kept across refreshes and saved
    /// in settings per table and column).
    pub user_widths: Rc<RefCell<BTreeSet<String>>>,
    /// Thumbnail key for each reference cell, so `ThumbReady` can fill in an
    /// arrived icon with `set_cell_image` without resetting the selection.
    pub cell_icons: RefCell<Vec<Vec<Option<ThumbKey>>>>,
    /// Set for a grid showing a list nested inside an outer list row.
    pub parent: Option<NestedListBinding>,
    /// Index of the tab holding this grid.
    pub tab_index: usize,
    /// Fixed list length when `min_items == max_items`; no row buttons are shown.
    pub fixed_len: Option<usize>,
    /// Total-chance summary label under a drop grid.
    pub summary: Option<Handle<Label>>,
    /// Last view-only simulation run for a drop grid.
    pub simulated: RefCell<Option<SimulatedDrops>>,
    /// Kept invalid cell input (typed text and reason) until corrected or canceled.
    pub errors: RefCell<BTreeMap<(usize, usize), CellError>>,
}

/// One grid cell's pending invalid input.
#[derive(Debug, Clone)]
pub(crate) struct CellError {
    pub text: String,
    pub message: String,
}

/// A view-only drop simulation cached on its grid so edits can invalidate it.
#[derive(Debug, Clone)]
pub(crate) struct SimulatedDrops {
    rules: Vec<DropRule>,
    result: DropSimulation,
}

#[derive(Debug, Clone)]
enum GridPathSource {
    Fixed(FieldPath),
    Nested {
        outer_path: FieldPath,
        field_name: String,
        row: Rc<Cell<usize>>,
    },
}

impl GridPathSource {
    fn current(&self) -> FieldPath {
        match self {
            Self::Fixed(path) => path.clone(),
            Self::Nested {
                outer_path,
                field_name,
                row,
            } => nested_list_path(outer_path, field_name, row.get()),
        }
    }
}

fn nested_list_path(outer_path: &FieldPath, field_name: &str, row: usize) -> FieldPath {
    if row == usize::MAX {
        FieldPath::new(format!("{}.{}", outer_path.as_str(), field_name))
    } else {
        outer_path.index(row).field(field_name)
    }
}

/// A small registry entry for a live computed hint beside a field.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HintKind {
    DropRate,
    TalkRate,
    Choice { labels: Vec<String> },
    Hidden,
}

#[derive(Debug, Clone)]
pub(crate) struct HintBinding {
    label: Handle<Label>,
    kind: HintKind,
}

/// Inline graphic-field thumbnail button state.
#[derive(Debug, Clone)]
pub(crate) struct GfxFieldBinding {
    pub(crate) button: Handle<Button<Msg>>,
    pub(crate) gfx_file: String,
    /// True for a `doll_graphic` field, whose thumbnail/picker file comes from
    /// the item's equip slot and (for armor) gender rather than a fixed library.
    pub(crate) doll: bool,
    /// Whether the inline thumbnail/picker button is currently shown.
    pub(crate) visible: Cell<bool>,
    /// Actual thumbnail image size last set on the button (0,0 before first refresh).
    pub(crate) image_size: Cell<(i32, i32)>,
}

/// Alternative widgets a scalar field can switch between as a record's
/// controlling field changes its presentation (`[[fields.cases]]`).
#[derive(Debug, Clone, Default)]
pub(crate) struct ScalarVariants {
    pub(crate) int_spin: Option<Handle<SpinEdit<Msg>>>,
    pub(crate) int_edit: Option<Handle<Edit<Msg>>>,
    pub(crate) str_edit: Option<Handle<Edit<Msg>>>,
    pub(crate) bool_check: Option<Handle<CheckBox<Msg>>>,
    pub(crate) checkbox: Option<Handle<CheckBox<Msg>>>,
    pub(crate) enum_combo: Option<Handle<ComboBox<Msg>>>,
    pub(crate) choice: Option<Handle<ComboBox<Msg>>>,
    pub(crate) reference: Option<RefField>,
    pub(crate) stat_group: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct FieldMeta {
    pub(crate) label: String,
    pub(crate) help: String,
}

#[derive(Debug, Clone)]
struct FieldHint {
    text: String,
    warn: bool,
}

/// One scalar field's layout handles inside a tab or the header.
#[derive(Debug, Clone)]
pub(crate) struct ScalarCell {
    pub(crate) path: FieldPath,
    pub(crate) field: Field,
    pub(crate) schema_table: String,
    pub(crate) label: Handle<Label>,
    pub(crate) unit: Option<Handle<Label>>,
    /// Hidden range/max-length label retained for tooltip data and tests; it
    /// is never drawn in the field row.
    pub(crate) range: Option<Handle<Label>>,
    pub(crate) hint: Option<Handle<Label>>,
    /// The "..." smart graphic picker button for a `graphic:<file>` or
    /// `doll_graphic` field.
    pub(crate) picker: Option<Handle<Button<Msg>>>,
    /// Optional action link beside the field ("Show on map" for a coordinate map).
    pub(crate) action_link: Option<Handle<LinkLabel<Msg>>>,
    /// The "Pick on map…" button for a coordinate map field.
    pub(crate) coord_pick: Option<Handle<Button<Msg>>>,
    /// Coordinate triple binding when this field can be a coordinate map.
    pub(crate) coord: Option<CoordBinding>,
    /// Active coordinate role when this field is a map/X/Y of a triple.
    pub(crate) coord_axis: Option<CoordAxis>,
    /// Every widget variant this field can present for its cases.
    pub(crate) variants: ScalarVariants,
    /// Inline validation message shown next to the field (hidden when valid).
    pub(crate) error: Handle<Label>,
}

/// One nested list (e.g. shop craft ingredients) inside an outer list cell.
#[derive(Debug, Clone)]
struct NestedCell {
    field_name: String,
    path: FieldPath,
    label: Handle<Label>,
    explanation: Option<Handle<Label>>,
    grid: Handle<Grid<Msg>>,
    columns: Vec<GridColumnSpec>,
    user_widths: Rc<RefCell<BTreeSet<String>>>,
    buttons: Vec<Handle<Button<Msg>>>,
    summary: Option<Handle<Label>>,
}

/// One list field's layout handles inside a tab.
#[derive(Debug, Clone)]
pub(crate) struct ListCell {
    pub(crate) path: FieldPath,
    field: Field,
    explanation: Option<Handle<Label>>,
    pub(crate) grid: Handle<Grid<Msg>>,
    columns: Vec<GridColumnSpec>,
    user_widths: Rc<RefCell<BTreeSet<String>>>,
    pub(crate) buttons: Vec<Handle<Button<Msg>>>,
    summary: Option<Handle<Label>>,
    simulate: Option<Handle<Button<Msg>>>,
    nested: Vec<NestedCell>,
    /// Helpful explanation shown inside the grid when the list is empty.
    pub(crate) empty_label: Option<Handle<Label>>,
}

/// A fixed-count list of primitive references inside a master-detail row
/// (for example the four required spells of a skill): a compact button that
/// opens the generic slot editor.
#[derive(Debug, Clone)]
pub(crate) struct RefListFieldUi {
    pub(crate) field: Field,
    pub(crate) button: Handle<Button<Msg>>,
    pub(crate) max_slots: usize,
}

/// One entry of the generic reference-list modal (its picker row).
#[derive(Debug, Clone)]
pub(crate) struct RefListOption {
    pub(crate) id: i64,
    #[allow(dead_code)]
    pub(crate) key: Option<Key>,
    pub(crate) name: String,
    pub(crate) icon_key: Option<ThumbKey>,
}

/// State of the generic fixed-reference-list modal (required spells etc.):
/// a searchable checklist of the target table's records, capped at the
/// field's fixed slot count.
#[derive(Clone)]
pub(crate) struct RefListModal {
    pub(crate) form: FormId,
    #[allow(dead_code)]
    pub(crate) filter: Handle<Edit<Msg>>,
    pub(crate) list: Handle<ListView<Msg>>,
    pub(crate) chosen_label: Handle<Label>,
    pub(crate) clear_button: Handle<Button<Msg>>,
    pub(crate) draft: Vec<i64>,
    pub(crate) entries: Vec<RefListOption>,
    pub(crate) list_images: ImageList,
    pub(crate) image_indices: HashMap<ThumbKey, usize>,
    /// Entries shown in the list after filtering, in display order.
    pub(crate) rows: Vec<usize>,
    pub(crate) filter_text: String,
    pub(crate) slots: usize,
    pub(crate) list_path: FieldPath,
    pub(crate) field_name: String,
    pub(crate) row: usize,
    #[allow(dead_code)]
    pub(crate) table: String,
}

impl std::fmt::Debug for RefListModal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefListModal")
            .field("form", &self.form)
            .field("draft", &self.draft)
            .field("slots", &self.slots)
            .finish()
    }
}

/// Generic master-detail presentation for one list-of-struct field
/// (`widget = "master_detail"`): a table of chosen columns on the left and a
/// generated form for the selected row on the right.
#[derive(Clone)]
pub(crate) struct MasterDetailUi {
    pub(crate) page_index: usize,
    pub(crate) list_path: FieldPath,
    pub(crate) list_group: Handle<GroupBox>,
    pub(crate) list_grid: Handle<Grid<Msg>>,
    pub(crate) list_buttons: Vec<Handle<Button<Msg>>>,
    pub(crate) detail_group: Handle<GroupBox>,
    pub(crate) detail_help: Handle<Label>,
    pub(crate) detail_cells: Vec<ScalarCell>,
    pub(crate) detail_lists: Vec<RefListFieldUi>,
    pub(crate) selected_row: Rc<Cell<usize>>,
    pub(crate) bound_row: Cell<usize>,
    pub(crate) detail_names: Vec<String>,
}

impl std::fmt::Debug for MasterDetailUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterDetailUi")
            .field("page_index", &self.page_index)
            .field("list_path", &self.list_path)
            .field("selected_row", &self.selected_row.get())
            .finish()
    }
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum TabItem {
    Scalar(ScalarCell),
    List(ListCell),
}

#[derive(Debug, Clone)]
pub(crate) struct SectionLayout {
    pub(crate) caption: String,
    /// The schema caption without the dynamic row count.
    pub(crate) base_caption: String,
    pub(crate) group: Handle<GroupBox>,
    pub(crate) items: Vec<TabItem>,
    /// Hidden dim line shown in place of the group when every field in the
    /// section does not apply to the current record.
    pub(crate) collapsed_label: Handle<Label>,
    pub(crate) collapsed: Cell<bool>,
    pub(crate) scheme_table: String,
    pub(crate) group_name: String,
    pub(crate) group_help: Option<Handle<Label>>,
}

/// The reusable "Referenced by (N)" list used in a Record panel: a heading,
/// a fixed-height scrollable list of icon + name links, or a dim
/// "Not referenced" note when empty. Record editors place it beside or below
/// their header fields; other editors (the skill master) can build and lay out
/// the same widget with [`build_references_list`] and
/// [`layout_references_list`].
#[derive(Debug, Clone)]
pub(crate) struct ReferencesWidget {
    pub(crate) panel: Handle<Panel>,
    pub(crate) heading: Handle<Label>,
    pub(crate) scroll: Handle<ScrollBox>,
    pub(crate) empty: Handle<Label>,
    pub(crate) links: Vec<Handle<LinkLabel<Msg>>>,
    pub(crate) captions: Vec<String>,
    pub(crate) icon_keys: Vec<(Handle<LinkLabel<Msg>>, ThumbKey)>,
    /// Group heading labels inside the scroll list, in display order.
    pub(crate) group_headings: Vec<Handle<Label>>,
    /// Full group captions including the row count (`Spawns on (2)`).
    #[allow(dead_code)]
    pub(crate) group_captions: Vec<String>,
    /// Row order inside the scroll list: group headings and links.
    pub(crate) row_kinds: Vec<ReferenceListRow>,
    /// "Attach to <source>..." button when a schema polymorphic reference can
    /// point at this record's table.
    pub(crate) attach_button: Option<Handle<Button<Msg>>>,
    /// Last laid-out panel bounds relative to the Record group, so a refresh
    /// of a background document can re-layout the rebuilt rows without a
    /// live widget rect.
    pub(crate) layout_bounds: Cell<Option<(i32, i32, i32, i32)>>,
}

/// One row slot in the grouped references list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReferenceListRow {
    Heading(usize),
    Link(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct TabLayout {
    pub(crate) caption: String,
    /// The tab caption without its dynamic row count.
    pub(crate) base_caption: String,
    pub(crate) description: String,
    /// `None` for the single no-tab page (classes, inns, skill masters).
    pub(crate) sheet: Option<Handle<TabSheet>>,
    pub(crate) scroll: Handle<ScrollBox>,
    pub(crate) container: Handle<Panel>,
    pub(crate) sections: Vec<SectionLayout>,
    /// Last laid-out content height of this tab's container.
    pub(crate) content_height: Cell<i32>,
    /// Fixed-height page content (links are laid out once).
    pub(crate) fixed_height: Option<i32>,
    /// False when every field in the tab does not apply to the current record.
    pub(crate) enabled: Cell<bool>,
    pub(crate) disabled_reason: RefCell<String>,
    /// Overlay that dims and blocks a disabled tab's strip cell.
    pub(crate) disabled_overlay: Option<Handle<Canvas<Msg>>>,
    /// Path of the `widget = "master_detail"` list owning this page, if any.
    pub(crate) master_detail: Option<FieldPath>,
    /// The class derived-stat curve page (no field sections; a canvas chart).
    pub(crate) stat_curve: bool,
    /// Tabs shown instead of side-by-side panels when a page has several
    /// single-list sections and the window is too narrow to show them together.
    pub(crate) section_tabs: Option<Handle<TabControl<Msg>>>,
    /// Indices of the sections represented by `section_tabs`.
    pub(crate) section_tab_indices: Vec<usize>,
    /// Selected tab among `section_tab_indices`.
    pub(crate) active_section_tab: Cell<usize>,
}

#[derive(Debug, Clone)]
struct HeaderLayout {
    group: Handle<GroupBox>,
    cells: Vec<ScalarCell>,
}

/// Remembered focus, caret and scroll for one record editor tab.
#[derive(Debug, Clone, Default)]
pub(crate) struct FocusMemory {
    pub field: Option<FieldPath>,
    pub cell: Option<(usize, usize)>,
    pub caret: Option<usize>,
    pub scroll: Point,
    pub recorded: bool,
}

/// State for one open record document.
#[derive(Debug, Clone)]
pub struct RecordEditor {
    pub target: RecordRef,
    /// The scrolling box of the active tab (kept for focus/navigation helpers).
    pub scroll: Handle<ScrollBox>,
    #[allow(dead_code)]
    pub root: Handle<Panel>,
    pub pages: Option<Handle<PageControl<Msg>>>,
    pub header: Handle<Panel>,
    pub preview_host: Option<Handle<ScrollBox>>,
    pub help_pane: Handle<Panel>,
    pub help_background: Handle<Canvas<Msg>>,
    pub help_title_label: Handle<Label>,
    pub help_body_label: Handle<Label>,
    pub help_toggle: Handle<Button<Msg>>,
    pub help_expanded: Cell<bool>,
    pub help_height: Cell<i32>,
    /// The header Record panel's "Referenced by (N)" list.
    pub references: ReferencesWidget,
    /// Read-only class derived-stat curve shown on the Stat Curve tab.
    pub(crate) stat_curve: Option<StatCurve>,
    pub fields: BTreeMap<FieldPath, FieldBinding>,
    /// Field paths in the order their widgets were created (schema order, header first).
    pub field_order: Vec<FieldPath>,
    pub grids: BTreeMap<FieldPath, GridBinding>,
    /// The "..." or inline graphic button for each `graphic:<file>` or
    /// `doll_graphic` field.
    pub gfx_picker_buttons: BTreeMap<FieldPath, Handle<Button<Msg>>>,
    /// The compact "..." button that opens the graphics browser at the
    /// current graphic for each `graphic:<file>` or `doll_graphic` field.
    pub gfx_browse_buttons: BTreeMap<FieldPath, Handle<Button<Msg>>>,
    /// Inline thumbnail/label button state for `graphic:<file>` fields.
    pub(crate) gfx_fields: BTreeMap<FieldPath, GfxFieldBinding>,
    /// NPC, item or spell preview panel when the table has one.
    pub preview: Option<RecordPreview>,
    /// Shared bitmap source for synchronous graphic-field thumbnails.
    pub(crate) bitmaps: Option<AppBitmapSource>,
    pub active_tab: usize,
    /// Arena page state when this record is an arena.
    pub(crate) arena: Option<Box<crate::arena_doc::ArenaUi>>,
    /// The text currently shown in the description pane (exposed for tests).
    pub help_title: RefCell<String>,
    pub help_body: RefCell<String>,
    width: Cell<i32>,
    /// Last known root height, so hidden document refreshes keep the compact layout.
    height: Cell<i32>,
    preview_height: i32,
    header_layout: HeaderLayout,
    pub(crate) tab_layouts: Vec<TabLayout>,
    pub(crate) hints: BTreeMap<FieldPath, HintBinding>,
    pub(crate) field_meta: BTreeMap<FieldPath, FieldMeta>,
    pub(crate) field_tabs: BTreeMap<FieldPath, usize>,
    /// Whether a field logically carries an inline range (hidden in the form;
    /// its exact bounds live in the tooltip and help strip).
    pub(crate) range_visible: BTreeMap<FieldPath, bool>,
    /// Generic master-detail lists, keyed by list field path.
    pub(crate) master_details: BTreeMap<FieldPath, MasterDetailUi>,
    /// Open generic fixed-reference-list modal, if any.
    pub(crate) ref_list_modal: Option<RefListModal>,
    /// Project revision the references list was last built from.
    pub(crate) references_revision: u64,
    /// Field paths with kept invalid input and the inline reason to show.
    pub(crate) field_errors: BTreeMap<FieldPath, String>,
    /// The kept invalid text per field path, so a master-detail row keeps its
    /// typed value when you select another row and return.
    pub(crate) field_error_texts: BTreeMap<FieldPath, String>,
    /// Remembered field, grid cell, caret and scroll per editor tab.
    pub(crate) tab_memory: BTreeMap<usize, FocusMemory>,
    /// Whether the initial first-field focus for this document happened.
    pub(crate) initial_focus_done: Cell<bool>,
}

#[allow(dead_code)]
impl RecordEditor {
    /// Captions of every visible tab in order. No-tab editors (classes, inns,
    /// skill masters) return an empty list because they have one untabbed page.
    pub fn tab_captions(&self) -> Vec<String> {
        self.tab_layouts
            .iter()
            .filter(|tab| tab.sheet.is_some())
            .map(|tab| tab.caption.clone())
            .collect()
    }

    /// The caption of the active tab.
    pub fn active_tab_caption(&self) -> String {
        self.tab_layouts
            .get(self.active_tab)
            .map(|tab| tab.caption.clone())
            .unwrap_or_default()
    }

    /// The current description pane title and body.
    pub fn help_text(&self) -> (String, String) {
        (
            self.help_title.borrow().clone(),
            self.help_body.borrow().clone(),
        )
    }

    /// The caption of the active tab without its dynamic row count.
    pub fn active_tab_base_caption(&self) -> String {
        self.tab_layouts
            .get(self.active_tab)
            .map(|tab| tab.base_caption.clone())
            .unwrap_or_default()
    }

    /// The scroll box of a named tab, for tests and navigation.
    pub fn tab_scroll(&self, caption: &str) -> Option<Handle<ScrollBox>> {
        self.tab_layouts
            .iter()
            .find(|tab| tab.caption == caption || tab.base_caption == caption)
            .map(|tab| tab.scroll)
    }

    /// The live hint/note label bound to a field (drop chance, boss choice note).
    pub fn hint_label(&self, path: &FieldPath) -> Option<Handle<Label>> {
        self.hints.get(path).map(|hint| hint.label)
    }

    /// The hidden encoding range/max-length label bound to a field, if it has
    /// one and applies to the current record (tests inspect its caption).
    pub(crate) fn range_label(&self, path: &FieldPath) -> Option<Handle<Label>> {
        if !self.range_visible.get(path).copied().unwrap_or(true) {
            return None;
        }
        if let Some(cell) = self
            .header_layout
            .cells
            .iter()
            .find(|cell| &cell.path == path)
        {
            return cell.range;
        }
        for tab in &self.tab_layouts {
            for section in &tab.sections {
                for item in &section.items {
                    if let TabItem::Scalar(cell) = item
                        && &cell.path == path
                    {
                        return cell.range;
                    }
                }
            }
        }
        for detail in self.master_details.values() {
            if let Some(cell) = detail.detail_cells.iter().find(|cell| &cell.path == path) {
                return cell.range;
            }
        }
        None
    }

    /// The "Record" group box beside (or under) the preview, for tests.
    pub fn record_group(&self) -> Handle<GroupBox> {
        self.header_layout.group
    }

    /// Scalar fields shown in the Record header group, for layout tests.
    pub(crate) fn header_cells(&self) -> &[ScalarCell] {
        &self.header_layout.cells
    }

    /// Reports scalar controls whose input is narrower than `min_input_width`
    /// or whose label text is clipped. Hidden controls are skipped.
    pub fn readability_violations(&self, ui: &Ui<Msg>, min_input_width: i32) -> Vec<String> {
        let mut violations = Vec::new();
        if let Some(preview) = &self.preview {
            preview.readability_violations(ui, &mut violations);
        }
        for (index, cell) in self.header_layout.cells.iter().enumerate() {
            audit_scalar_readability(
                ui,
                &format!("Record field {index}"),
                cell,
                &self.fields,
                min_input_width,
                &mut violations,
            );
        }
        for tab in &self.tab_layouts {
            for section in &tab.sections {
                for (index, item) in section.items.iter().enumerate() {
                    if let TabItem::Scalar(cell) = item {
                        audit_scalar_readability(
                            ui,
                            &format!("{} / {} field {index}", tab.caption, section.caption),
                            cell,
                            &self.fields,
                            min_input_width,
                            &mut violations,
                        );
                    }
                }
            }
        }
        violations
    }

    /// Walks every laid-out control (header, preview and the visible tab) and
    /// reports any that leaves its parent group's inner rect, inset by
    /// `margin`. Hidden controls (inactive tabs, hidden preview parts) are
    /// skipped.
    pub fn layout_violations(&self, ui: &Ui<Msg>, margin: i32) -> Vec<String> {
        let mut violations = Vec::new();
        if let (Some(header_rect), Some(group_rect)) = (
            ui.widget_rect(self.header),
            ui.widget_rect(self.header_layout.group),
        ) {
            audit_rect(
                &mut violations,
                "header",
                "Record group",
                header_rect,
                group_rect,
                0,
            );
        }
        if let Some(preview) = &self.preview {
            if let Some(host) = self.preview_host
                && let (Some(host_rect), Some(group_rect)) =
                    (ui.widget_rect(host), ui.widget_rect(preview.group()))
            {
                audit_rect(
                    &mut violations,
                    "preview host",
                    "preview group",
                    host_rect,
                    group_rect,
                    0,
                );
            }
            preview.layout_violations(ui, margin, &mut violations);
        }
        if ui[self.header_layout.group].is_visible()
            && let Some(group_rect) = ui.widget_rect(self.header_layout.group)
        {
            for (index, cell) in self.header_layout.cells.iter().enumerate() {
                audit_scalar_cell(
                    ui,
                    group_rect,
                    margin,
                    &format!("Record field {index}"),
                    cell,
                    &self.fields,
                    &mut violations,
                );
            }
            audit_control(
                ui,
                group_rect,
                margin,
                "Record",
                "references panel",
                self.references.panel,
                &mut violations,
            );
            if let Some(panel_rect) = ui.widget_rect(self.references.panel) {
                audit_control(
                    ui,
                    panel_rect,
                    0,
                    "References",
                    "heading",
                    self.references.heading,
                    &mut violations,
                );
                audit_control(
                    ui,
                    panel_rect,
                    0,
                    "References",
                    "list",
                    self.references.scroll,
                    &mut violations,
                );
                audit_control(
                    ui,
                    panel_rect,
                    0,
                    "References",
                    "empty",
                    self.references.empty,
                    &mut violations,
                );
            }
        }
        for tab in &self.tab_layouts {
            let Some(container_rect) = ui.widget_rect(tab.container) else {
                continue;
            };
            if tab.stat_curve {
                if let Some(curve) = self.stat_curve.as_ref() {
                    audit_control(
                        ui,
                        container_rect,
                        margin,
                        "Stat Curve",
                        "allocation combo",
                        curve.allocation_combo,
                        &mut violations,
                    );
                    audit_control(
                        ui,
                        container_rect,
                        margin,
                        "Stat Curve",
                        "allocation note",
                        curve.allocation_label,
                        &mut violations,
                    );
                    audit_control(
                        ui,
                        container_rect,
                        margin,
                        "Stat Curve",
                        "canvas",
                        curve.canvas,
                        &mut violations,
                    );
                    audit_control(
                        ui,
                        container_rect,
                        margin,
                        "Stat Curve",
                        "readout",
                        curve.readout_label,
                        &mut violations,
                    );
                }
                continue;
            }
            for section in &tab.sections {
                if section.collapsed.get() {
                    audit_control(
                        ui,
                        container_rect,
                        margin,
                        &tab.caption,
                        "collapsed notice",
                        section.collapsed_label,
                        &mut violations,
                    );
                    continue;
                }
                let Some(group_rect) = ui.widget_rect(section.group) else {
                    continue;
                };
                if let Some(help) = section.group_help {
                    audit_control(
                        ui,
                        group_rect,
                        margin,
                        &format!("{} / {}", tab.caption, section.caption),
                        "group help",
                        help,
                        &mut violations,
                    );
                }
                if section.caption.is_empty() {
                    // The page container itself is still the outer bound.
                    audit_rect(
                        &mut violations,
                        &tab.caption,
                        "page content",
                        container_rect,
                        group_rect,
                        0,
                    );
                } else {
                    audit_rect(
                        &mut violations,
                        &tab.caption,
                        &section.caption,
                        container_rect,
                        group_rect,
                        0,
                    );
                }
                let section_margin = if ui[section.group].is_framed() {
                    margin
                } else {
                    0
                };
                for (index, item) in section.items.iter().enumerate() {
                    match item {
                        TabItem::Scalar(cell) => audit_scalar_cell(
                            ui,
                            group_rect,
                            section_margin,
                            &format!("{} / {} field {index}", tab.caption, section.caption),
                            cell,
                            &self.fields,
                            &mut violations,
                        ),
                        TabItem::List(cell) => audit_list_cell(
                            ui,
                            group_rect,
                            section_margin,
                            &format!("{} / {}", tab.caption, section.caption),
                            index,
                            cell,
                            &mut violations,
                        ),
                    }
                }
            }
        }
        violations
    }
}

#[allow(clippy::too_many_arguments)]
fn audit_rect(
    violations: &mut Vec<String>,
    parent_name: &str,
    child_name: &str,
    parent: Rect,
    child: Rect,
    margin: i32,
) {
    let inner = Rect::new(
        parent.x + margin,
        parent.y + margin,
        parent.width - 2 * margin,
        parent.height - 2 * margin,
    );
    if child.x < inner.x
        || child.y < inner.y
        || child.right() > inner.right()
        || child.bottom() > inner.bottom()
    {
        violations.push(format!(
            "{parent_name} / {child_name}: {child:?} outside inner {inner:?}"
        ));
    }
}

fn audit_control<W: Widget<Msg>>(
    ui: &Ui<Msg>,
    parent: Rect,
    margin: i32,
    parent_name: &str,
    child_name: &str,
    handle: Handle<W>,
    violations: &mut Vec<String>,
) {
    if let Some(child) = ui.widget_rect(handle) {
        audit_rect(violations, parent_name, child_name, parent, child, margin);
    }
}

fn audit_scalar_readability(
    ui: &Ui<Msg>,
    parent_name: &str,
    cell: &ScalarCell,
    fields: &BTreeMap<FieldPath, FieldBinding>,
    min_input_width: i32,
    violations: &mut Vec<String>,
) {
    let Some(label_rect) = ui.widget_rect(cell.label) else {
        return;
    };
    let needed = ui.text_size(ui[cell.label].caption(), false).width;
    if label_rect.width < needed {
        violations.push(format!(
            "{parent_name} label `{}`: {} px, needs {needed} px",
            cell.field.name, label_rect.width
        ));
    }
    let Some(binding) = fields.get(&cell.path) else {
        return;
    };
    let mut check_width = |name: &str, width: i32, minimum: i32| {
        if width < minimum {
            violations.push(format!(
                "{parent_name} {name}: {width} px, minimum {minimum} px"
            ));
        }
    };
    // Numeric spin boxes intentionally use a compact fixed width; growing
    // text/ref/combo inputs still honour `min_input_width`.
    let numeric_minimum = min_input_width.min(SPIN_MIN_WIDTH);
    match binding {
        FieldBinding::IntSpin { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, numeric_minimum);
            }
        }
        FieldBinding::IntEdit { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, numeric_minimum);
            }
        }
        FieldBinding::Str { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, min_input_width);
            }
        }
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, min_input_width);
            }
        }
        FieldBinding::Bool { widget } | FieldBinding::Checkbox { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, 17);
            }
        }
        FieldBinding::Ref { field } => {
            if let (Some(focus), Some(drop)) =
                (ui.widget_rect(field.focus), ui.widget_rect(field.drop))
            {
                check_width(&cell.field.name, drop.right() - focus.x, min_input_width);
            }
        }
    }
}

fn audit_scalar_cell(
    ui: &Ui<Msg>,
    group: Rect,
    margin: i32,
    parent_name: &str,
    cell: &ScalarCell,
    fields: &BTreeMap<FieldPath, FieldBinding>,
    violations: &mut Vec<String>,
) {
    let label = format!("{} label", cell.field.name);
    audit_control(
        ui,
        group,
        margin,
        parent_name,
        &label,
        cell.label,
        violations,
    );
    if let Some(binding) = fields.get(&cell.path) {
        match binding {
            FieldBinding::IntSpin { widget } => audit_control(
                ui,
                group,
                margin,
                parent_name,
                &cell.field.name,
                *widget,
                violations,
            ),
            FieldBinding::IntEdit { widget } => audit_control(
                ui,
                group,
                margin,
                parent_name,
                &cell.field.name,
                *widget,
                violations,
            ),
            FieldBinding::Str { widget } => audit_control(
                ui,
                group,
                margin,
                parent_name,
                &cell.field.name,
                *widget,
                violations,
            ),
            FieldBinding::Bool { widget } | FieldBinding::Checkbox { widget } => audit_control(
                ui,
                group,
                margin,
                parent_name,
                &cell.field.name,
                *widget,
                violations,
            ),
            FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => {
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    &cell.field.name,
                    *widget,
                    violations,
                )
            }
            FieldBinding::Ref { field } => {
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    "ref focus",
                    field.focus,
                    violations,
                );
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    "ref link",
                    field.link,
                    violations,
                );
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    "ref id",
                    field.id,
                    violations,
                );
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    "ref drop",
                    field.drop,
                    violations,
                );
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    "ref none",
                    field.none,
                    violations,
                );
                audit_control(
                    ui,
                    group,
                    margin,
                    parent_name,
                    "ref broken",
                    field.broken,
                    violations,
                );
            }
        }
    }
    if let Some(picker) = cell.picker {
        audit_control(ui, group, margin, parent_name, "picker", picker, violations);
    }
    if let Some(pick) = cell.coord_pick {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            "coord picker",
            pick,
            violations,
        );
    }
    if let Some(link) = cell.action_link {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            "action link",
            link,
            violations,
        );
    }
    if let Some(unit) = cell.unit {
        audit_control(ui, group, margin, parent_name, "unit", unit, violations);
    }
    if let Some(range) = cell.range {
        audit_control(ui, group, margin, parent_name, "range", range, violations);
    }
    if let Some(hint) = cell.hint {
        audit_control(ui, group, margin, parent_name, "hint", hint, violations);
    }
}

fn audit_list_cell(
    ui: &Ui<Msg>,
    group: Rect,
    margin: i32,
    parent_name: &str,
    index: usize,
    cell: &ListCell,
    violations: &mut Vec<String>,
) {
    let prefix = format!("list {index}");
    if let Some(explanation) = cell.explanation {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            &format!("{prefix} explanation"),
            explanation,
            violations,
        );
    }
    audit_control(
        ui,
        group,
        margin,
        parent_name,
        &format!("{prefix} grid"),
        cell.grid,
        violations,
    );
    for (button_index, button) in cell.buttons.iter().enumerate() {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            &format!("{prefix} button {button_index}"),
            *button,
            violations,
        );
    }
    if let Some(summary) = cell.summary {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            &format!("{prefix} summary"),
            summary,
            violations,
        );
    }
    if let Some(simulate) = cell.simulate {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            &format!("{prefix} simulate button"),
            simulate,
            violations,
        );
    }
    for nested in &cell.nested {
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            "nested label",
            nested.label,
            violations,
        );
        if let Some(explanation) = nested.explanation {
            audit_control(
                ui,
                group,
                margin,
                parent_name,
                "nested explanation",
                explanation,
                violations,
            );
        }
        audit_control(
            ui,
            group,
            margin,
            parent_name,
            "nested grid",
            nested.grid,
            violations,
        );
        for button in &nested.buttons {
            audit_control(
                ui,
                group,
                margin,
                parent_name,
                "nested button",
                *button,
                violations,
            );
        }
        if let Some(summary) = nested.summary {
            audit_control(
                ui,
                group,
                margin,
                parent_name,
                "nested summary",
                summary,
                violations,
            );
        }
    }
}

/// Humanises a schema field name: `min_amount` becomes `Min amount`.
pub fn humanize_name(name: &str) -> String {
    crate::display::humanize_slug(name)
}

pub(crate) fn field_label(field: &Field) -> String {
    crate::display::field_label(field)
}

fn field_help(field: &Field) -> String {
    field.hints.help.clone().unwrap_or_default()
}

/// Field help with the encoding limit appended for the widget tooltip:
/// `Range 0–64008` for integers, `Max length 24` for strings. Integer bounds
/// come from the record's resolved presentation (per-case bounds override the
/// base field). Reference fields store an internal record number, never a
/// number the user typed, so their range is omitted (r3-shop finding 8).
fn field_help_with_encoding(
    help: &str,
    field: &Field,
    bounds: Option<(i64, i64)>,
    is_reference: bool,
) -> String {
    let limit = match &field.ty {
        FieldType::Int { min, max } if !is_reference => {
            let (min, max) = bounds.unwrap_or((*min, *max));
            Some(format!("Range {}", format_range(min, max)))
        }
        FieldType::String { max_length } => Some(format!("Max length {max_length}")),
        _ => None,
    };
    let Some(limit) = limit else {
        return help.to_owned();
    };
    if help.is_empty() {
        limit
    } else {
        format!("{help}\n{limit}")
    }
}

/// A short one-line tooltip for a field: its encoding range when it has one, otherwise its
/// first sentence cut to 80 characters. The full help stays in the help strip and in the
/// widget's accessible description.
pub(crate) fn compact_field_hint(help: &str) -> String {
    if let Some(limit) = help
        .lines()
        .find(|line| line.starts_with("Range ") || line.starts_with("Max length "))
    {
        return limit.to_owned();
    }
    let first = help
        .split(". ")
        .next()
        .unwrap_or(help)
        .trim_end_matches('.');
    if first.chars().count() <= 80 {
        first.to_owned()
    } else {
        let mut out: String = first.chars().take(79).collect();
        out.push('\u{2026}');
        out
    }
}

/// One short line for a widget tooltip: the encoding limit when there is one,
/// otherwise the first sentence of the help trimmed to a short line. Full help
/// text lives in the help strip, never in a large yellow tooltip.
fn short_single_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return String::new();
    }
    let sentence = line
        .split_once(". ")
        .map(|(first, _)| first.trim_end_matches('.'))
        .unwrap_or(line.trim_end_matches('.'));
    const MAX_CHARS: usize = 62;
    let count = sentence.chars().count();
    let mut out: String = sentence.chars().take(MAX_CHARS).collect();
    if count > MAX_CHARS {
        out.pop();
        out.push('\u{2026}');
    }
    out
}

fn field_tooltip_text(
    help: &str,
    field: &Field,
    bounds: Option<(i64, i64)>,
    is_reference: bool,
) -> String {
    match &field.ty {
        FieldType::Int { min, max } if !is_reference => {
            let (min, max) = bounds.unwrap_or((*min, *max));
            format!("Range {}", format_range(min, max))
        }
        FieldType::String { max_length } => format!("Max length {max_length}"),
        _ => short_single_line(help),
    }
}

/// Formats one range bound with thousands separators (`64008` -> `64,008`).
/// The same rule is used everywhere a range is shown so bounds read the same
/// in editors, tooltips and map entity forms.
pub(crate) fn format_range_bound(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if value < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// Formats a closed range `min–max` with grouped thousands (`0–64,008`).
/// Shared by record editors, schema fields and map entity forms.
pub(crate) fn format_range(min: i64, max: i64) -> String {
    format!(
        "{}\u{2013}{}",
        format_range_bound(min),
        format_range_bound(max)
    )
}

pub(crate) fn field_range_label(field: &Field, bounds: Option<(i64, i64)>) -> Option<String> {
    match &field.ty {
        FieldType::Int { min, max } => {
            let (min, max) = bounds.unwrap_or((*min, *max));
            Some(format_range(min, max))
        }
        FieldType::String { max_length } => Some(format!("max {max_length}")),
        _ => None,
    }
}

pub(crate) fn field_range_hint(field: &Field, bounds: Option<(i64, i64)>) -> String {
    match &field.ty {
        FieldType::Int { min, max } => {
            let (min, max) = bounds.unwrap_or((*min, *max));
            format!(
                "Range {}\u{2013}{}",
                format_range_bound(min),
                format_range_bound(max)
            )
        }
        FieldType::String { max_length } => format!("Max length {max_length}"),
        _ => String::new(),
    }
}

/// The encoding capacity of an integer field in the schema's layouts, falling
/// back to the field's declared range when no layout encodes it.
fn field_storage_capacity(schema: Option<&Schema>, path: &FieldPath, field: &Field) -> (i64, i64) {
    match &field.ty {
        FieldType::Int { min, max } => schema
            .and_then(|schema| schema.int_storage_capacity(path.as_str()))
            .unwrap_or((*min, *max)),
        _ => (0, 0),
    }
}

/// Plain-word warning shown when an integer value fits the encoding but lies
/// outside the game range declared by the schema (or the matching case's
/// narrower range).
fn out_of_range_warning(
    field: &Field,
    value: Option<&Value>,
    bounds: Option<(i64, i64)>,
) -> Option<String> {
    let Some(Value::Int(number)) = value else {
        return None;
    };
    let FieldType::Int { min, max } = &field.ty else {
        return None;
    };
    let (min, max) = bounds.unwrap_or((*min, *max));
    if *number >= min && *number <= max {
        return None;
    }
    Some(format!(
        "{number} is outside the usual range {}\u{2013}{}. The game may not handle it.",
        format_range_bound(min),
        format_range_bound(max)
    ))
}

/// Marks an out-of-range integer field's label (and its game-range label when
/// shown) in the error colour, matching broken-reference text. The widget
/// tooltip is set separately to the warning text.
fn mark_scalar_range_warning(ui: &mut Ui<Msg>, cell: &ScalarCell, warning: Option<&str>) {
    if !matches!(cell.field.ty, FieldType::Int { .. }) {
        return;
    }
    let warn = warning.is_some();
    ui[cell.label].set_text_color(warn.then_some(TextColor::Role(ColorRole::ErrorText)));
    if let Some(range) = cell.range {
        ui[range].set_text_color(Some(if warn {
            TextColor::Role(ColorRole::ErrorText)
        } else {
            TextColor::Role(ColorRole::GrayText)
        }));
    }
}

fn field_has_checkbox_widget(field: &Field) -> bool {
    field.hints.widget.as_deref() == Some("checkbox")
}

fn field_has_choice_widget(field: &Field) -> bool {
    field.hints.widget.as_deref() == Some("choice") && !field.hints.labels.is_empty()
}

fn field_graphic_file(field: &Field) -> Option<&str> {
    field.roles.iter().find_map(|role| match role {
        Role::Graphic(Some(file)) => Some(file.as_str()),
        _ => None,
    })
}

fn field_has_gfx_picker(field: &Field) -> bool {
    field
        .roles
        .iter()
        .chain(
            field
                .hints
                .cases
                .iter()
                .flat_map(|case| case.roles.iter().flatten()),
        )
        .any(|role| matches!(role, Role::Graphic(Some(_)) | Role::DollGraphic))
}

fn spin_width_for_field(field: &Field) -> i32 {
    let digits = match &field.ty {
        FieldType::Int { min, max } => {
            let max_digits = min.unsigned_abs().to_string().len();
            let min_digits = max.unsigned_abs().to_string().len();
            max_digits.max(min_digits).clamp(1, 10)
        }
        _ => 5,
    };
    (digits as i32 * 8 + 48).clamp(SPIN_MIN_WIDTH, SPIN_MAX_WIDTH)
}

/// Human name of a formula stat group, parsed from its doc comment
/// (`"Stat group 0 (Melee in EOSERV's formulas.ini): ..."` -> `"Melee"`).
fn stat_group_label(id: u32, doc: &str) -> String {
    if let Some(start) = doc.find('(') {
        let rest = &doc[start + 1..];
        let inner = rest.split(')').next().unwrap_or(rest).trim();
        let name = inner.split(" in ").next().unwrap_or(inner).trim();
        if !name.is_empty() {
            return name.to_owned();
        }
    }
    format!("Stat group {id}")
}

fn stat_group_choices(project: &Project, current: i64) -> (Vec<String>, Option<usize>) {
    let max_key = project
        .formulas
        .stat_groups
        .keys()
        .next_back()
        .copied()
        .unwrap_or(0);
    let current_id = u32::try_from(current).unwrap_or(0);
    let end = max_key.max(current_id);
    let mut labels = Vec::new();
    for id in 0..=end {
        let label = match project.formulas.stat_groups.get(&id) {
            Some(group) => stat_group_label(id, &group.doc),
            None if id == current_id && current_id > max_key => {
                format!("Stored value {current}")
            }
            None => format!("Stat group {id}"),
        };
        labels.push(label);
    }
    let selected = if current >= 0 && (current as usize) < labels.len() {
        Some(current as usize)
    } else if !labels.is_empty() {
        Some(labels.len() - 1)
    } else {
        None
    };
    (labels, selected)
}

fn schema_uses_tabs(project: &Project, target: &RecordRef, schema: &Schema) -> bool {
    let ordered = ordered_fields(schema);
    let mut pages: Vec<String> = Vec::new();
    for field in &ordered {
        if hidden_field(field, false) || tab_is_header(field) {
            continue;
        }
        if matches!(field.ty, FieldType::List { .. }) {
            if has_master_detail_widget(field) {
                pages.push(field_tab_caption(field, &ordered, false));
            }
        } else {
            let caption = scalar_tab_caption(field, &ordered, false);
            if !pages.contains(&caption) {
                pages.push(caption);
            }
        }
    }
    for field in &ordered {
        if hidden_field(field, false) || tab_is_header(field) {
            continue;
        }
        if matches!(field.ty, FieldType::List { .. }) && !has_master_detail_widget(field) {
            let caption = field_tab_caption(field, &ordered, false);
            if !pages.contains(&caption) {
                pages.push(caption);
            }
        }
    }
    for attached in project.attached_schemas(&target.table) {
        pages.push(format!("attached:{}", attached.table));
    }
    pages.len() > 1
}

fn ordered_fields(schema: &Schema) -> Vec<Field> {
    let mut fields: Vec<(usize, Field)> = schema.fields.iter().cloned().enumerate().collect();
    fields.sort_by_key(|(index, field)| (field.hints.order.unwrap_or(i64::MAX), *index));
    fields.into_iter().map(|(_, field)| field).collect()
}

fn hidden_field(field: &Field, attached_owner: bool) -> bool {
    field.reserved || field.role(&Role::Id) || (attached_owner && field.role(&Role::Owner))
}

fn tab_is_header(field: &Field) -> bool {
    if let Some(tab) = field.hints.tab.as_deref().filter(|tab| !tab.is_empty()) {
        return tab.eq_ignore_ascii_case("Header");
    }
    // A graphic role field shows its picture in the header even when the
    // schema does not name the Header tab (built-in tables set it explicitly;
    // fields added to a custom table need not).
    field
        .roles
        .iter()
        .any(|role| matches!(role, Role::Graphic(Some(_))))
}

fn explicit_tab(field: &Field) -> Option<&str> {
    field.hints.tab.as_deref().filter(|tab| !tab.is_empty())
}

/// The tab where the field's section group already lives, when other visible
/// fields in the same group name a page tab. Header fields do not count as a
/// page tab. The most common tab wins; ties keep the first in form order.
fn group_tab_caption(field: &Field, ordered: &[Field], attached_owner: bool) -> Option<String> {
    let group = field_section_caption(field);
    let mut counts: Vec<(String, usize)> = Vec::new();
    for other in ordered {
        if other.name == field.name || hidden_field(other, attached_owner) {
            continue;
        }
        if field_section_caption(other) != group {
            continue;
        }
        let Some(tab) = explicit_tab(other) else {
            continue;
        };
        if tab.eq_ignore_ascii_case("Header") {
            continue;
        }
        if let Some((_, count)) = counts.iter_mut().find(|(caption, _)| caption == tab) {
            *count += 1;
        } else {
            counts.push((tab.to_owned(), 1));
        }
    }
    let mut best: Option<(String, usize)> = None;
    for (caption, count) in counts {
        if best
            .as_ref()
            .is_none_or(|(_, best_count)| count > *best_count)
        {
            best = Some((caption, count));
        }
    }
    best.map(|(caption, _)| caption)
}

fn scalar_tab_caption(field: &Field, ordered: &[Field], attached_owner: bool) -> String {
    explicit_tab(field)
        .map(str::to_owned)
        .or_else(|| group_tab_caption(field, ordered, attached_owner))
        .unwrap_or_else(|| "General".to_owned())
}

fn field_section_caption(field: &Field) -> String {
    field
        .hints
        .group
        .clone()
        .filter(|group| !group.is_empty())
        .unwrap_or_else(|| "General".to_owned())
}

fn field_tab_caption(field: &Field, ordered: &[Field], attached_owner: bool) -> String {
    explicit_tab(field)
        .map(str::to_owned)
        .or_else(|| group_tab_caption(field, ordered, attached_owner))
        .or_else(|| field.hints.group.clone().filter(|group| !group.is_empty()))
        .unwrap_or_else(|| field_label(field))
}

fn tab_rank(table: &str, caption: &str) -> usize {
    let order: &[&str] = match table {
        "items" => &["General", "Stats"],
        "npcs" => &["General", "Combat", "Drops", "Talk"],
        "spells" => &["General", "Combat"],
        "shops" => &["General", "Trades", "Crafts"],
        "classes" => &["General"],
        "inns" => &["General"],
        "drops" => &["Drops"],
        "talk" => &["Talk"],
        _ => &[],
    };
    order
        .iter()
        .position(|candidate| *candidate == caption)
        .unwrap_or(100)
}

fn fixed_list_len(ty: &FieldType) -> Option<usize> {
    match ty {
        FieldType::List {
            min_items,
            max_items,
            ..
        } if min_items == max_items && *min_items > 0 => Some(*min_items as usize),
        _ => None,
    }
}

fn drop_rate_field(fields: &[Field]) -> Option<&Field> {
    fields.iter().find(|field| field.role(&Role::DropRate))
}

/// Extracts drop rules from grid rows using schema roles, in row order.
pub(crate) fn drop_rules(item_fields: &[Field], rows: &[Value]) -> Vec<DropRule> {
    let rate = item_fields.iter().find(|field| field.role(&Role::DropRate));
    let min = item_fields
        .iter()
        .find(|field| field.role(&Role::MinAmount));
    let max = item_fields
        .iter()
        .find(|field| field.role(&Role::MaxAmount));
    let number = |row: &Value, field: Option<&Field>| -> i64 {
        let (Value::Struct(record), Some(field)) = (row, field) else {
            return 0;
        };
        match record.get(&field.name) {
            Some(Value::Int(value)) => *value,
            _ => 0,
        }
    };
    rows.iter()
        .map(|row| DropRule {
            rate: number(row, rate),
            min_amount: number(row, min),
            max_amount: number(row, max),
        })
        .collect()
}

/// Runs the view-only drop simulation for `path` and caches it on the grid.
/// The result is invalidated automatically when the rows change.
pub(crate) fn simulate_drops_for_grid(
    editor: &RecordEditor,
    project: &Project,
    path: &FieldPath,
) -> Option<DropSimulation> {
    let grid = editor.grids.get(path)?;
    let rows = match edit::value_at_editor(project, &editor.target, &grid.path) {
        Ok(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    let rules = drop_rules(&grid.item_fields, &rows);
    let result = drops::simulate_drops(
        &rules,
        drops::DEFAULT_SIMULATION_KILLS,
        drops::DEFAULT_SIMULATION_SEED,
    );
    *grid.simulated.borrow_mut() = Some(SimulatedDrops {
        rules,
        result: result.clone(),
    });
    Some(result)
}

fn hint_kind(_schema_table: &str, field: &Field) -> Option<HintKind> {
    if field_has_choice_widget(field) {
        Some(HintKind::Choice {
            labels: field.hints.labels.clone(),
        })
    } else if field.role(&Role::DropRate) {
        Some(HintKind::DropRate)
    } else if field.role(&Role::TalkRate) {
        Some(HintKind::TalkRate)
    } else {
        None
    }
}

fn format_thousands(value: u64) -> String {
    let raw = value.to_string();
    let mut out = String::with_capacity(raw.len() + raw.len() / 3);
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn compute_hint(kind: &HintKind, value: Option<&Value>) -> Option<FieldHint> {
    let Some(Value::Int(value)) = value else {
        return None;
    };
    let value = *value;
    match kind {
        HintKind::DropRate => Some(FieldHint {
            text: drops::format_percent(value),
            warn: false,
        }),
        HintKind::TalkRate => {
            let warn = value > 100;
            let text = match value {
                0 => "0% (never)".to_owned(),
                1..=99 => format!("{value}% chance"),
                100 => "100% (always)".to_owned(),
                _ => format!("{value}% (always)"),
            };
            Some(FieldHint { text, warn })
        }
        HintKind::Choice { labels } => {
            if value < 0 || value as usize >= labels.len() {
                Some(FieldHint {
                    text: format!("Stored value {value} (preserved)"),
                    warn: false,
                })
            } else {
                None
            }
        }
        HintKind::Hidden => None,
    }
}

fn binding_id(binding: &FieldBinding) -> WidgetId {
    match binding {
        FieldBinding::IntSpin { widget } => widget.id(),
        FieldBinding::IntEdit { widget } => widget.id(),
        FieldBinding::Str { widget } => widget.id(),
        FieldBinding::Bool { widget } => widget.id(),
        FieldBinding::Checkbox { widget } => widget.id(),
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => widget.id(),
        FieldBinding::Ref { field } => field.focus.id(),
    }
}

fn wrap_lines(ui: &Ui<Msg>, text: &str, width: i32, bold: bool) -> Vec<String> {
    let space = ui.text_size(" ", bold).width.max(1);
    let width = width.max(20);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        let mut line_width = 0;
        for word in paragraph.split_whitespace() {
            let word_width = ui.text_size(word, bold).width;
            if !line.is_empty() && line_width + space + word_width > width {
                lines.push(std::mem::take(&mut line));
                line_width = 0;
            }
            if !line.is_empty() {
                line.push(' ');
                line_width += space;
            }
            line.push_str(word);
            line_width += word_width;
        }
        lines.push(line);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn wrapped_label_height(ui: &Ui<Msg>, text: &str, width: i32) -> i32 {
    if text.is_empty() {
        return 0;
    }
    (wrap_lines(ui, text, width, false).len() as i32) * 13 + 4
}

#[derive(Debug, Clone)]
struct SectionSpec {
    caption: String,
    fields: Vec<Field>,
}

#[derive(Debug, Clone)]
struct PageSpec {
    caption: String,
    description: String,
    scalar_tab: bool,
    master_detail: Option<Field>,
    sections: Vec<SectionSpec>,
}

pub(crate) fn create_page(
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    caption: &str,
    description: String,
    _scalar_tab: bool,
) -> usize {
    let _ = doc_key;
    let (sheet, scroll) = if let Some(pages) = editor.pages {
        let sheet = ui.add(pages, TabSheet::new(caption.to_owned()));
        let scroll = ui.add(
            sheet,
            ScrollBox::new().align(Align::Client).bounds(0, 0, 640, 200),
        );
        (Some(sheet), scroll)
    } else {
        let root = editor.root;
        let scroll = ui.add(
            root,
            ScrollBox::new().align(Align::None).bounds(0, 0, 640, 200),
        );
        (None, scroll)
    };
    let container = ui.add(scroll, Panel::new().bounds(0, 0, GROUP_WIDTH, 48));
    let tab_index = editor.tab_layouts.len();
    let tab_doc = doc_key.clone();
    let section_tabs = ui.add(
        container,
        TabControl::new()
            .with_accessible_name("List tabs")
            .tabs(Vec::<String>::new())
            .visible(false)
            .bounds(0, 0, 100, 100)
            .on_change(move |position| {
                Msg::Editor(EditorMsg::SectionTab {
                    doc: tab_doc.clone(),
                    tab: tab_index,
                    section: position,
                })
            }),
    );
    let disabled_overlay = sheet.map(|_| {
        ui.add(
            editor.root,
            Canvas::new()
                .visible(false)
                .with_hint("")
                .bounds(0, 0, 1, 1),
        )
    });
    let index = editor.tab_layouts.len();
    editor.tab_layouts.push(TabLayout {
        caption: caption.to_owned(),
        base_caption: caption.to_owned(),
        description,
        sheet,
        scroll,
        container,
        sections: Vec::new(),
        content_height: Cell::new(48),
        fixed_height: None,
        enabled: Cell::new(true),
        disabled_reason: RefCell::new(String::new()),
        disabled_overlay,
        master_detail: None,
        stat_curve: false,
        section_tabs: Some(section_tabs),
        section_tab_indices: Vec::new(),
        active_section_tab: Cell::new(0),
    });
    index
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn add_section(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    page_index: usize,
    caption: &str,
    group_help: Option<&str>,
    schema_table: &str,
    group_name: &str,
) -> usize {
    let container = editor.tab_layouts[page_index].container;
    let group = ui.add(
        container,
        GroupBox::new(caption.to_owned()).bounds(0, 0, GROUP_WIDTH, 48),
    );
    let group_help = group_help
        .filter(|help| !help.trim().is_empty())
        .map(|help| {
            ui.add(
                group,
                Label::new(help)
                    .word_wrap(true)
                    .show_accel_char(false)
                    .text_color(ColorRole::GrayText)
                    .bounds(FIELD_X, 0, GROUP_WIDTH - 2 * FIELD_X, 14),
            )
        });
    let collapsed_label = ui.add(
        container,
        Label::new("")
            .word_wrap(true)
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .visible(false)
            .bounds(0, 0, GROUP_WIDTH, 14),
    );
    let section_index = editor.tab_layouts[page_index].sections.len();
    editor.tab_layouts[page_index].sections.push(SectionLayout {
        caption: caption.to_owned(),
        base_caption: caption.to_owned(),
        group,
        items: Vec::new(),
        collapsed_label,
        collapsed: Cell::new(false),
        scheme_table: schema_table.to_owned(),
        group_name: group_name.to_owned(),
        group_help,
    });
    section_index
}

pub(crate) fn bind_field(editor: &mut RecordEditor, path: FieldPath, binding: FieldBinding) {
    if !editor.fields.contains_key(&path) {
        editor.field_order.push(path.clone());
    }
    editor.fields.insert(path, binding);
}

fn presentation_label(field: &Field, presentation: &FieldPresentation) -> String {
    presentation
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| field_label(field))
}

fn presentation_help(field: &Field, presentation: &FieldPresentation) -> String {
    presentation
        .help
        .clone()
        .or_else(|| field.hints.help.clone())
        .unwrap_or_default()
}

fn presentation_unit(field: &Field, presentation: &FieldPresentation) -> Option<String> {
    presentation
        .unit
        .clone()
        .or_else(|| field.hints.unit.clone())
}

/// Whether a unit word repeats the field label (so `Level requirement: 0`
/// with unit `level` does not print "level" twice, and `Gold` after
/// `Sleep cost` stays visible).
fn unit_redundant(label: &str, unit: &str) -> bool {
    let unit = unit.trim().to_lowercase();
    if unit.is_empty() {
        return true;
    }
    label
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .any(|word| word.to_lowercase() == unit)
}

/// Appends a schema unit label to a formatted value unless the label already
/// contains that unit as a word (so `HP: 10` with unit `hp` does not repeat it,
/// while `Cast time: 2` with unit `units` and `Respawn: 60` with unit `s` do).
pub(crate) fn format_value_with_unit(label: &str, value: String, unit: Option<&str>) -> String {
    let Some(unit) = unit.map(str::trim).filter(|unit| !unit.is_empty()) else {
        return value;
    };
    if unit_redundant(label, unit) {
        value
    } else {
        format!("{value} {unit}")
    }
}

fn field_can_have_ref(field: &Field) -> bool {
    field.reference.is_some()
        || field
            .hints
            .cases
            .iter()
            .any(|case| case.reference.is_some())
}

fn field_can_have_choice(field: &Field) -> bool {
    field_has_choice_widget(field)
        || field
            .hints
            .cases
            .iter()
            .any(|case| case.widget.as_deref() == Some("choice") && !case.labels.is_empty())
}

fn field_can_have_checkbox(field: &Field) -> bool {
    field_has_checkbox_widget(field)
        || field
            .hints
            .cases
            .iter()
            .any(|case| case.widget.as_deref() == Some("checkbox"))
}

fn choice_labels(field: &Field, presentation: &FieldPresentation) -> Vec<String> {
    if presentation.widget.as_deref() == Some("choice") && !presentation.labels.is_empty() {
        presentation.labels.clone()
    } else {
        field.hints.labels.clone()
    }
}

fn binding_for_presentation(
    variants: &ScalarVariants,
    field: &Field,
    presentation: &FieldPresentation,
    schema_table: &str,
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
) -> Option<FieldBinding> {
    let wants_choice = variants.stat_group
        || (presentation.widget.as_deref() == Some("choice")
            && !choice_labels(field, presentation).is_empty());
    if wants_choice && let Some(widget) = variants.choice {
        let labels = if variants.stat_group {
            let number = match edit::value_at_editor(project, target, path) {
                Ok(Value::Int(number)) => number,
                _ => 0,
            };
            stat_group_choices(project, number).0
        } else {
            choice_labels(field, presentation)
        };
        return Some(FieldBinding::Choice { widget, labels });
    }
    if presentation.widget.as_deref() == Some("checkbox")
        && let Some(widget) = variants.checkbox
    {
        return Some(FieldBinding::Checkbox { widget });
    }
    if presentation.reference.is_some()
        && let Some(field) = &variants.reference
    {
        return Some(FieldBinding::Ref {
            field: field.clone(),
        });
    }
    match &field.ty {
        FieldType::Int { .. } => {
            if let Some(widget) = variants.int_spin {
                Some(FieldBinding::IntSpin { widget })
            } else {
                variants
                    .int_edit
                    .map(|widget| FieldBinding::IntEdit { widget })
            }
        }
        FieldType::String { .. } => variants.str_edit.map(|widget| FieldBinding::Str { widget }),
        FieldType::Bool => variants
            .bool_check
            .map(|widget| FieldBinding::Bool { widget }),
        FieldType::Enum { name } => variants.enum_combo.map(|widget| FieldBinding::Enum {
            widget,
            schema_table: schema_table.to_owned(),
            enum_name: name.clone(),
        }),
        FieldType::Struct(_) | FieldType::List { .. } => None,
    }
}

#[derive(Clone)]
pub(crate) enum FieldPathSource {
    Fixed(FieldPath),
    Dynamic {
        list_path: FieldPath,
        field_name: String,
        row: Rc<Cell<usize>>,
    },
}

impl FieldPathSource {
    fn current(&self) -> FieldPath {
        match self {
            Self::Fixed(path) => path.clone(),
            Self::Dynamic {
                list_path,
                field_name,
                row,
            } => FieldPath::new(format!(
                "{}[{}].{}",
                list_path.as_str(),
                row_now(row),
                field_name
            )),
        }
    }

    fn ref_path(&self) -> RefPath {
        match self {
            Self::Fixed(path) => RefPath::Fixed(path.clone()),
            Self::Dynamic { .. } => {
                let source = self.clone();
                RefPath::Dynamic(Rc::new(move || source.current()))
            }
        }
    }

    /// A path source for a sibling field in the same record/struct row.
    fn sibling(&self, base_path: &FieldPath, field_name: &str) -> Self {
        match self {
            Self::Fixed(_) => Self::Fixed(base_path.field(field_name)),
            Self::Dynamic { list_path, row, .. } => Self::Dynamic {
                list_path: list_path.clone(),
                field_name: field_name.to_owned(),
                row: row.clone(),
            },
        }
    }
}

fn row_now(selected: &Rc<Cell<usize>>) -> usize {
    let row = selected.get();
    if row == usize::MAX { 0 } else { row }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scalar_cell(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    project: &Project,
    schema: Option<&Schema>,
    schema_table: &str,
    base_path: &FieldPath,
    path: FieldPath,
    field: &Field,
    record: &Record,
    condition_record: &Record,
) -> ScalarCell {
    build_scalar_cell_with_path(
        ui,
        group,
        doc_key,
        editor,
        project,
        schema,
        schema_table,
        base_path,
        FieldPathSource::Fixed(path),
        schema.map_or(&[], |schema| schema.fields.as_slice()),
        field,
        record,
        condition_record,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_scalar_cell_with_path(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    project: &Project,
    schema: Option<&Schema>,
    schema_table: &str,
    base_path: &FieldPath,
    path_source: FieldPathSource,
    scope_fields: &[Field],
    field: &Field,
    record: &Record,
    condition_record: &Record,
    compact_label: bool,
) -> ScalarCell {
    let path = path_source.current();
    let coord_axis = coord_picker::axis_for_field(field, condition_record);
    let initial_presentation = field.presentation_for(condition_record);
    let full_label = presentation_label(field, &initial_presentation);
    let label_caption = if compact_label {
        let short = full_label.split_whitespace().next().unwrap_or(&full_label);
        format!("{short}:")
    } else {
        format!("{full_label}:")
    };
    let raw_help = presentation_help(field, &initial_presentation);
    let is_reference = initial_presentation.reference.is_some()
        || field.reference.is_some()
        || field.element_reference.is_some();
    let help = field_help_with_encoding(
        &raw_help,
        field,
        initial_presentation.int_bounds(),
        is_reference,
    );
    let tooltip = field_tooltip_text(
        &raw_help,
        field,
        initial_presentation.int_bounds(),
        is_reference,
    );
    let unit_text = presentation_unit(field, &initial_presentation);
    let value = record.get(&field.name);
    let number = match value {
        Some(Value::Int(number)) => *number,
        Some(Value::Bool(flag)) => i64::from(*flag),
        _ => 0,
    };
    let label = ui.add(
        group,
        Label::new(label_caption)
            .with_hint(tooltip.clone())
            .with_accessible_description(help.clone())
            .bounds(FIELD_X, 0, INPUT_MAX_WIDTH, 14),
    );

    let is_int = matches!(field.ty, FieldType::Int { .. });
    let is_stat_group = field.role(&Role::StatGroup);
    let plain_int_possible = is_int
        && !is_stat_group
        && field.reference.is_none()
        && !field_has_choice_widget(field)
        && !field_has_checkbox_widget(field);

    let mut variants = ScalarVariants {
        stat_group: is_stat_group,
        ..ScalarVariants::default()
    };

    // Numeric text/spin variant. The spin range is the encoding capacity so a
    // stored value outside the narrower game range stays visible and editable;
    // the range label still shows the game range.
    if plain_int_possible {
        let (capacity_min, capacity_max) = field_storage_capacity(schema, &path, field);
        let fits_i32 = capacity_min >= i64::from(i32::MIN)
            && capacity_max <= i64::from(i32::MAX)
            && number >= i64::from(i32::MIN)
            && number <= i64::from(i32::MAX);
        if fits_i32 {
            let (min_i32, max_i32) = (capacity_min as i32, capacity_max as i32);
            let widget = SpinEdit::new()
                .range(min_i32, max_i32)
                .with_value(number as i32)
                .with_hint(tooltip.clone())
                .with_accessible_description(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let source = path_source.clone();
                    move |value| {
                        Msg::Editor(EditorMsg::Int {
                            doc: doc.clone(),
                            path: source.current(),
                            value: i64::from(value),
                        })
                    }
                })
                .on_text({
                    let doc = doc_key.clone();
                    let source = path_source.clone();
                    move |text| {
                        Msg::Editor(EditorMsg::SpinText {
                            doc: doc.clone(),
                            path: source.current(),
                            text,
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 21)
                .visible(false);
            variants.int_spin = Some(ui.add(group, widget));
        } else {
            let widget = Edit::new(number.to_string())
                .with_hint(tooltip.clone())
                .with_accessible_description(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let source = path_source.clone();
                    move |text| {
                        Msg::Editor(EditorMsg::IntText {
                            doc: doc.clone(),
                            path: source.current(),
                            text,
                        })
                    }
                })
                .on_escape(Msg::Editor(EditorMsg::CancelField {
                    doc: doc_key.clone(),
                    path: path_source.current(),
                }))
                .bounds(0, 0, INPUT_MAX_WIDTH, 21)
                .visible(false);
            variants.int_edit = Some(ui.add(group, widget));
        }
    }

    // Reference picker variant (base `ref` and/or a `cases` ref override).
    if field_can_have_ref(field) {
        let field_widget = ref_field::build_ref_field_with_path(
            ui,
            group,
            doc_key,
            path_source.ref_path(),
            0,
            0,
            INPUT_MAX_WIDTH,
            help.clone(),
        );
        variants.reference = Some(field_widget);
    }

    // Choice combo variant (base `widget = "choice"` or a case override).
    if is_stat_group || field_can_have_choice(field) {
        let labels = if is_stat_group {
            let (labels, _) = stat_group_choices(project, number);
            labels
        } else {
            choice_labels(field, &initial_presentation)
        };
        let selected = if number >= 0 && (number as usize) < labels.len() {
            Some(number as usize)
        } else if !labels.is_empty() {
            Some(labels.len() - 1)
        } else {
            None
        };
        let mut combo = ComboBox::new()
            .style(ComboStyle::DropDownList)
            .items(labels.clone())
            .with_hint(tooltip.clone())
            .with_accessible_description(help.clone())
            .on_change({
                let doc = doc_key.clone();
                let source = path_source.clone();
                move |row| {
                    Msg::Editor(EditorMsg::Int {
                        doc: doc.clone(),
                        path: source.current(),
                        value: row.map(|row| row as i64).unwrap_or(0),
                    })
                }
            })
            .bounds(0, 0, INPUT_MAX_WIDTH, 21)
            .visible(false);
        if let Some(row) = selected {
            combo = combo.with_selected(row);
        }
        variants.choice = Some(ui.add(group, combo));
    }

    if field_can_have_checkbox(field) {
        let widget = CheckBox::new("")
            .checked(number != 0)
            .with_hint(tooltip.clone())
            .with_accessible_description(help.clone())
            .on_change({
                let doc = doc_key.clone();
                let source = path_source.clone();
                move |value| {
                    Msg::Editor(EditorMsg::Int {
                        doc: doc.clone(),
                        path: source.current(),
                        value: i64::from(value),
                    })
                }
            })
            .bounds(0, 0, INPUT_MAX_WIDTH, 17)
            .visible(false);
        variants.checkbox = Some(ui.add(group, widget));
    }

    match &field.ty {
        FieldType::String { max_length } => {
            let text = match value {
                Some(Value::Str(text)) => text.clone(),
                _ => String::new(),
            };
            let widget = Edit::new(&text)
                .max_length(*max_length as usize)
                .with_hint(tooltip.clone())
                .with_accessible_description(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let source = path_source.clone();
                    move |value| {
                        Msg::Editor(EditorMsg::Str {
                            doc: doc.clone(),
                            path: source.current(),
                            value,
                            coalesce: true,
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 21)
                .visible(false);
            variants.str_edit = Some(ui.add(group, widget));
        }
        FieldType::Bool => {
            let checked = matches!(value, Some(Value::Bool(true)));
            let widget = CheckBox::new("")
                .checked(checked)
                .with_hint(tooltip.clone())
                .with_accessible_description(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let source = path_source.clone();
                    move |value| {
                        Msg::Editor(EditorMsg::Bool {
                            doc: doc.clone(),
                            path: source.current(),
                            value,
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 17)
                .visible(false);
            variants.bool_check = Some(ui.add(group, widget));
        }
        FieldType::Enum { name } => {
            let enum_variants = schema
                .and_then(|schema| schema.enum_def(name))
                .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let labels = schema
                .map(|schema| crate::display::enum_display_labels(schema, name, &enum_variants))
                .unwrap_or_else(|| enum_variants.clone());
            let (items, selected) = enum_items(&labels, &enum_variants, value);
            let mut combo = ComboBox::new()
                .style(ComboStyle::DropDownList)
                .items(items)
                .with_hint(tooltip.clone())
                .with_accessible_description(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let source = path_source.clone();
                    move |row| {
                        Msg::Editor(EditorMsg::Enum {
                            doc: doc.clone(),
                            path: source.current(),
                            row: row.unwrap_or(usize::MAX),
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 21)
                .visible(false);
            if let Some(row) = selected {
                combo = combo.with_selected(row);
            }
            variants.enum_combo = Some(ui.add(group, combo));
        }
        FieldType::Struct(_) => {
            ui.add(
                group,
                Label::new("(nested record)").bounds(0, 0, INPUT_MAX_WIDTH, 14),
            );
        }
        FieldType::Int { .. } | FieldType::List { .. } => {}
    }

    // Give every input variant the field label as its accessible name.
    if let Some(widget) = variants.int_spin {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(widget) = variants.int_edit {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(widget) = variants.str_edit {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(widget) = variants.bool_check {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(widget) = variants.checkbox {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(widget) = variants.enum_combo {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(widget) = variants.choice {
        ui[widget].set_accessible_name(full_label.clone());
    }
    if let Some(field_widget) = &variants.reference {
        ui[field_widget.focus].set_accessible_name(full_label.clone());
        ui[field_widget.link].set_accessible_name(full_label.clone());
        ui[field_widget.drop].set_accessible_name(format!("{full_label} picker"));
    }

    let mut picker = None;
    if field_has_gfx_picker(field) {
        let gfx_file = field_graphic_file(field).map(str::to_owned);
        let doll = gfx_file.is_none();
        let source = path_source.clone();
        let button = ui.add(
            group,
            Button::new("")
                .with_hint("Choose a graphic")
                .with_accessible_name(full_label.clone())
                .on_click(Msg::Editor(EditorMsg::OpenGfxPicker {
                    doc: doc_key.clone(),
                    path: source.current(),
                }))
                .bounds(0, 0, GRAPHIC_BUTTON_MIN_WIDTH, GRAPHIC_BUTTON_HEIGHT)
                .visible(false),
        );
        editor.gfx_picker_buttons.insert(path.clone(), button);
        let browse = ui.add(
            group,
            Button::new("\u{2026}")
                .with_hint("Open this graphic in the Graphics Browser")
                .with_accessible_name(format!("Browse {full_label}"))
                .on_click(Msg::Editor(EditorMsg::BrowseGfx {
                    doc: doc_key.clone(),
                    path: path.clone(),
                }))
                .bounds(0, 0, GRAPHIC_BROWSE_WIDTH, 21)
                .visible(false),
        );
        editor.gfx_browse_buttons.insert(path.clone(), browse);
        editor.gfx_fields.insert(
            path.clone(),
            GfxFieldBinding {
                button,
                gfx_file: gfx_file.unwrap_or_default(),
                doll,
                visible: Cell::new(false),
                image_size: Cell::new((0, 0)),
            },
        );
        picker = Some(button);
    }

    let unit_label = if field.hints.unit.is_some()
        || field
            .hints
            .cases
            .iter()
            .any(|case| case.unit.as_deref().is_some_and(|unit| !unit.is_empty()))
    {
        let unit = unit_text.unwrap_or_default();
        let show = !unit_redundant(&full_label, &unit);
        Some(ui.add(
            group,
            Label::new(unit).bounds(0, 0, UNIT_WIDTH, 14).visible(show),
        ))
    } else {
        None
    };

    let show_range = match &field.ty {
        FieldType::String { .. } => true,
        FieldType::Int { .. } => plain_int_possible && !field_has_gfx_picker(field),
        _ => false,
    };
    let range = show_range
        .then(|| field_range_label(field, initial_presentation.int_bounds()))
        .flatten()
        .map(|text| {
            let hint = field_range_hint(field, initial_presentation.int_bounds());
            ui.add(
                group,
                Label::new(text)
                    .show_accel_char(false)
                    .text_color(ColorRole::GrayText)
                    .with_hint(hint)
                    .bounds(FIELD_X, 0, INPUT_MAX_WIDTH, 14)
                    .visible(false),
            )
        });

    let mut coord_binding = None;
    let mut coord_pick = None;
    let mut action_link = None;
    if let Some(binding) = coord_picker::binding_for_field(scope_fields, condition_record, field) {
        let active =
            coord_picker::active_triple_for_map(scope_fields, condition_record, field).is_some();
        let map_path = path_source.current();
        let x_path = path_source
            .sibling(base_path, &binding.x_field.name)
            .current();
        let y_path = path_source
            .sibling(base_path, &binding.y_field.name)
            .current();
        let master_list = match &path_source {
            FieldPathSource::Dynamic { list_path, .. } => Some(list_path.clone()),
            FieldPathSource::Fixed(_) => None,
        };
        let x_bounds = coord_picker::field_bounds(&binding.x_field, condition_record);
        let y_bounds = coord_picker::field_bounds(&binding.y_field, condition_record);
        let (pick, link) = coord_picker::build_coord_controls(
            ui,
            group,
            doc_key,
            map_path,
            x_path,
            y_path,
            master_list,
            x_bounds,
            y_bounds,
            active,
        );
        ui[pick].set_accessible_name(format!("Pick {full_label} on map"));
        ui[link].set_accessible_name(format!("Show {full_label} on map"));
        coord_pick = Some(pick);
        action_link = Some(link);
        coord_binding = Some(binding);
    }

    let mut hint_handle = None;
    let base_hint = hint_kind(schema_table, field);
    let hint_k = if is_stat_group {
        Some(HintKind::Choice { labels: Vec::new() })
    } else if base_hint.is_some() {
        base_hint
    } else if field_can_have_choice(field) {
        Some(HintKind::Choice {
            labels: field.hints.labels.clone(),
        })
    } else {
        None
    };
    if let Some(kind) = hint_k {
        let label = ui.add(
            group,
            Label::new("")
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .bounds(0, 0, HINT_WIDTH, 14),
        );
        editor
            .hints
            .insert(path.clone(), HintBinding { label, kind });
        hint_handle = Some(label);
    }

    editor.field_meta.insert(
        path.clone(),
        FieldMeta {
            label: full_label,
            help,
        },
    );
    let error = ui.add(
        group,
        Label::new("")
            .show_accel_char(false)
            .text_color(ColorRole::ErrorText)
            .bounds(0, 0, 200, 14)
            .visible(false),
    );
    let cell = ScalarCell {
        path: path.clone(),
        field: field.clone(),
        schema_table: schema_table.to_owned(),
        label,
        unit: unit_label,
        range,
        hint: hint_handle,
        picker,
        action_link,
        coord_pick,
        coord: coord_binding,
        coord_axis,
        variants,
        error,
    };
    if let Some(binding) = binding_for_presentation(
        &cell.variants,
        field,
        &initial_presentation,
        schema_table,
        project,
        &editor.target,
        &path,
    ) {
        bind_field(editor, path, binding);
    }
    cell
}

#[allow(clippy::too_many_arguments)]
fn build_list_grid(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    source: &GridPathSource,
    schema: Option<&Schema>,
    columns: &[GridColumnSpec],
    y: i32,
    height: i32,
) -> Handle<Grid<Msg>> {
    let mut grid_builder = Grid::new()
        .header(true)
        .row_select(true)
        .hide_selection(false)
        .row_resize(false)
        .indicator(false)
        .entry_mode(true)
        .on_append_row_with({
            let doc = doc_key.clone();
            let source = source.clone();
            move || {
                Msg::Editor(EditorMsg::KeyboardAddRow {
                    doc: doc.clone(),
                    path: source.current(),
                })
            }
        })
        .on_insert_row_with({
            let doc = doc_key.clone();
            let source = source.clone();
            move || {
                Msg::Editor(EditorMsg::InsertRow {
                    doc: doc.clone(),
                    path: source.current(),
                })
            }
        })
        .on_duplicate_row_with({
            let doc = doc_key.clone();
            let source = source.clone();
            move || {
                Msg::Editor(EditorMsg::DuplicateRow {
                    doc: doc.clone(),
                    path: source.current(),
                })
            }
        })
        .on_move_row({
            let doc = doc_key.clone();
            let source = source.clone();
            move |delta| {
                Msg::Editor(EditorMsg::MoveRow {
                    doc: doc.clone(),
                    path: source.current(),
                    delta,
                })
            }
        })
        .on_escape({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col| {
                Msg::Editor(EditorMsg::GridEscape {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                })
            }
        })
        .on_column_resized({
            let doc = doc_key.clone();
            let source = source.clone();
            move |col, width| {
                Msg::Editor(EditorMsg::GridColumnResized {
                    doc: doc.clone(),
                    path: source.current(),
                    col,
                    width,
                })
            }
        })
        .on_column_autosize({
            let doc = doc_key.clone();
            let source = source.clone();
            move |col| {
                Msg::Editor(EditorMsg::GridColumnAutosize {
                    doc: doc.clone(),
                    path: source.current(),
                    col,
                })
            }
        })
        .on_edit({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, text| {
                Msg::Editor(EditorMsg::Cell {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    text,
                })
            }
        })
        .on_app_edit({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, anchor| {
                Msg::Ref(RefMsg::OpenGridPicker {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    anchor,
                    filter: None,
                })
            }
        })
        .on_app_edit_text({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, anchor, text| {
                Msg::Ref(RefMsg::OpenGridPicker {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    anchor,
                    filter: Some(text),
                })
            }
        })
        .on_context_menu({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, col, point| {
                Msg::Editor(EditorMsg::GridContext {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                    col,
                    point,
                })
            }
        })
        .on_select({
            let doc = doc_key.clone();
            let source = source.clone();
            move |row, _col| {
                Msg::Editor(EditorMsg::GridSelected {
                    doc: doc.clone(),
                    path: source.current(),
                    row,
                })
            }
        });
    for column in columns {
        let numeric = matches!(column.ty, FieldType::Int { .. })
            || matches!(
                column.computed,
                Some(
                    ComputedColumn::DropRatePercent { .. }
                        | ComputedColumn::SimulatedDropPercent
                        | ComputedColumn::RefListCount { .. }
                )
            );
        let mut grid_column = GridColumn::new(column.label.clone())
            .with_width(column_width(&column.ty, column.reference))
            .with_alignment(if numeric && !column.reference {
                Alignment::Right
            } else {
                Alignment::Left
            });
        grid_column = if matches!(
            column.computed,
            Some(ComputedColumn::DropRatePercent { .. })
        ) {
            // The chance column is typed as a percentage; the cell handler converts it
            // to the stored 1/64000 rate field on that row.
            grid_column.with_edit(GridEdit::Text)
        } else if column.computed.is_some() {
            grid_column.read_only()
        } else {
            match &column.ty {
                _ if column.reference => grid_column.app_edit(),
                FieldType::Int { .. } | FieldType::String { .. } => {
                    grid_column.with_edit(GridEdit::Text)
                }
                FieldType::Bool => grid_column.check(),
                FieldType::Enum { name } => {
                    let variants = schema
                        .and_then(|schema| schema.enum_def(name))
                        .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                        .unwrap_or_default();
                    let labels = schema
                        .map(|schema| crate::display::enum_display_labels(schema, name, &variants))
                        .unwrap_or_else(|| variants.clone());
                    grid_column.combo(labels)
                }
                FieldType::List { .. } | FieldType::Struct(_) => grid_column.read_only(),
            }
        };
        grid_builder = grid_builder.column(grid_column);
    }
    ui.add(group, grid_builder.bounds(FIELD_X, y, GROUP_WIDTH, height))
}

fn grid_height_for_rows(rows: usize) -> i32 {
    (((rows as i32) + 1) * 24 + 4).clamp(56, 120)
}

#[allow(clippy::too_many_arguments)]
fn build_list_buttons(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    list_path: &FieldPath,
    nested_field: Option<&str>,
) -> Vec<Handle<Button<Msg>>> {
    let mut buttons = Vec::new();
    let add = if let Some(field_name) = nested_field {
        ui.add(
            group,
            Button::new("&Add")
                .with_hint("Add a row")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::NestedAddRow {
                    doc: doc_key.clone(),
                    outer_path: list_path.clone(),
                    field_name: field_name.to_owned(),
                })),
        )
    } else {
        ui.add(
            group,
            Button::new("&Add")
                .with_hint("Add a row")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::AddRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                })),
        )
    };
    buttons.push(add);
    let remove = if let Some(field_name) = nested_field {
        ui.add(
            group,
            Button::new("&Remove")
                .with_hint("Remove the selected rows (Delete)")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::NestedRemoveRow {
                    doc: doc_key.clone(),
                    outer_path: list_path.clone(),
                    field_name: field_name.to_owned(),
                })),
        )
    } else {
        ui.add(
            group,
            Button::new("&Remove")
                .with_hint("Remove the selected rows (Delete)")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::RemoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                })),
        )
    };
    buttons.push(remove);
    let up = if let Some(field_name) = nested_field {
        ui.add(
            group,
            Button::new("&Up")
                .with_hint("Move the selected rows up (Alt+Up)")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::NestedMoveRow {
                    doc: doc_key.clone(),
                    outer_path: list_path.clone(),
                    field_name: field_name.to_owned(),
                    delta: -1,
                })),
        )
    } else {
        ui.add(
            group,
            Button::new("&Up")
                .with_hint("Move the selected rows up (Alt+Up)")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                    delta: -1,
                })),
        )
    };
    buttons.push(up);
    let down = if let Some(field_name) = nested_field {
        ui.add(
            group,
            Button::new("&Down")
                .with_hint("Move the selected rows down (Alt+Down)")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::NestedMoveRow {
                    doc: doc_key.clone(),
                    outer_path: list_path.clone(),
                    field_name: field_name.to_owned(),
                    delta: 1,
                })),
        )
    } else {
        ui.add(
            group,
            Button::new("&Down")
                .with_hint("Move the selected rows down (Alt+Down)")
                .bounds(0, 0, BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                    delta: 1,
                })),
        )
    };
    buttons.push(down);
    buttons
}

#[allow(clippy::too_many_arguments)]
fn build_list_cell(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    schema: Option<&Schema>,
    schema_table: &str,
    list_path: &FieldPath,
    field: &Field,
    item: &FieldType,
    value: Option<&Value>,
    tab_index: usize,
) -> ListCell {
    let (columns, item_fields) = columns_for_item(field, item);
    let nested_fields: Vec<Field> = item_fields
        .iter()
        .filter(|field| matches!(field.ty, FieldType::List { .. }) && !is_slot_list_field(field))
        .cloned()
        .collect();
    let fixed_len = fixed_list_len(&field.ty);
    let help = field_help(field);
    let explanation = if help.is_empty() {
        None
    } else {
        Some(
            ui.add(
                group,
                Label::new(help.clone())
                    .word_wrap(true)
                    .show_accel_char(false)
                    .bounds(0, 0, 400, 28),
            ),
        )
    };

    let rows = match value {
        Some(Value::List(values)) => values.len(),
        _ => 0,
    };
    let grid_height = grid_height_for_rows(rows);
    let source = GridPathSource::Fixed(list_path.clone());
    let grid = build_list_grid(
        ui,
        group,
        doc_key,
        &source,
        schema,
        &columns,
        FIELD_X,
        grid_height,
    );
    ui[grid].set_accessible_name(field_label(field));

    let buttons = if fixed_len.is_none() {
        build_list_buttons(ui, group, doc_key, list_path, None)
    } else {
        Vec::new()
    };
    let summary = if drop_rate_field(&item_fields).is_some() {
        Some(
            ui.add(
                group,
                Label::new("Total drop chance: 0.00%")
                    .show_accel_char(false)
                    .text_color(ColorRole::GrayText)
                    .bounds(0, 0, 400, 14),
            ),
        )
    } else {
        None
    };

    let simulate = drop_rate_field(&item_fields).map(|_| {
        ui.add(
            group,
            Button::new("Simulate Drops")
                .with_hint("Simulate 100,000 kills and show each drop's chance")
                .with_accessible_description(
                    "Run 100,000 simulated kills with the server's drop roll and show each row's chance.",
                )
                .bounds(0, 0, SIMULATE_BUTTON_WIDTH, 21)
                .on_click(Msg::Editor(EditorMsg::SimulateDrops {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                })),
        )
    });
    let outer_caption_field = item_fields
        .iter()
        .find(|field| field.reference.is_some())
        .or_else(|| {
            item_fields
                .iter()
                .find(|field| matches!(field.ty, FieldType::String { .. }))
        })
        .cloned();
    let user_widths = Rc::new(RefCell::new(BTreeSet::new()));
    editor.grids.insert(
        list_path.clone(),
        GridBinding {
            grid,
            path: list_path.clone(),
            schema_table: schema_table.to_owned(),
            item_fields: item_fields.clone(),
            columns: columns.clone(),
            user_widths: user_widths.clone(),
            cell_icons: RefCell::new(Vec::new()),
            parent: None,
            tab_index,
            fixed_len,
            summary,
            simulated: RefCell::new(None),
            errors: RefCell::new(BTreeMap::new()),
        },
    );

    let mut nested_cells = Vec::new();
    if !nested_fields.is_empty() {
        let selected_row = Rc::new(Cell::new(if rows > 0 { 0 } else { usize::MAX }));
        for nested_field in &nested_fields {
            let FieldType::List {
                item: inner_item, ..
            } = &nested_field.ty
            else {
                continue;
            };
            let (columns, item_fields) = columns_for_item(nested_field, inner_item);
            let nested_fixed = fixed_list_len(&nested_field.ty);
            let list_label = field_label(nested_field);
            let nested_help = field_help(nested_field);
            let label = ui.add(
                group,
                Label::new(list_label.clone())
                    .word_wrap(true)
                    .show_accel_char(false)
                    .bounds(0, 0, 300, 16),
            );
            let explanation = if nested_help.is_empty() {
                None
            } else {
                Some(
                    ui.add(
                        group,
                        Label::new(nested_help.clone())
                            .word_wrap(true)
                            .show_accel_char(false)
                            .bounds(0, 0, 400, 28),
                    ),
                )
            };
            let source = GridPathSource::Nested {
                outer_path: list_path.clone(),
                field_name: nested_field.name.clone(),
                row: selected_row.clone(),
            };
            let path = source.current();
            let grid = build_list_grid(
                ui,
                group,
                doc_key,
                &source,
                schema,
                &columns,
                20,
                NESTED_GRID_HEIGHT,
            );
            ui[grid].set_accessible_name(field_label(nested_field));
            let buttons = if nested_fixed.is_none() {
                build_list_buttons(ui, group, doc_key, list_path, Some(&nested_field.name))
            } else {
                Vec::new()
            };
            let summary = if drop_rate_field(&item_fields).is_some() {
                Some(
                    ui.add(
                        group,
                        Label::new("Total drop chance: 0.00%")
                            .show_accel_char(false)
                            .text_color(ColorRole::GrayText)
                            .bounds(0, 0, 400, 14),
                    ),
                )
            } else {
                None
            };
            let mut button_iter = buttons.iter().copied();
            editor.grids.insert(
                path.clone(),
                GridBinding {
                    grid,
                    path: path.clone(),
                    schema_table: schema_table.to_owned(),
                    item_fields,
                    columns: columns.clone(),
                    user_widths: user_widths.clone(),
                    cell_icons: RefCell::new(Vec::new()),
                    parent: Some(NestedListBinding {
                        outer_path: list_path.clone(),
                        field_name: nested_field.name.clone(),
                        list_label,
                        row: selected_row.clone(),
                        outer_caption_field: outer_caption_field.clone(),
                        label,
                        add: button_iter.next(),
                        remove: button_iter.next(),
                        up: button_iter.next(),
                        down: button_iter.next(),
                    }),
                    tab_index,
                    fixed_len: nested_fixed,
                    summary,
                    simulated: RefCell::new(None),
                    errors: RefCell::new(BTreeMap::new()),
                },
            );
            nested_cells.push(NestedCell {
                field_name: nested_field.name.clone(),
                path: path.clone(),
                label,
                explanation,
                grid,
                columns: columns.clone(),
                user_widths: user_widths.clone(),
                buttons,
                summary,
            });
        }
    }

    let noun = eostudio_core::link::sentence_case_label(&field_label(field));
    let empty_text = if help.is_empty() {
        format!("No {noun} yet. Add a row, or paste rows from a spreadsheet.")
    } else {
        format!("{help}\nNo {noun} yet. Add a row, or paste rows from a spreadsheet.")
    };
    let empty_label = Some(
        ui.add(
            group,
            Label::new(empty_text)
                .word_wrap(true)
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .bounds(0, 0, 300, 30)
                .visible(false),
        ),
    );
    ListCell {
        path: list_path.clone(),
        field: field.clone(),
        explanation,
        grid,
        columns: columns.clone(),
        user_widths,
        buttons,
        summary,
        simulate,
        nested: nested_cells,
        empty_label,
    }
}

fn enum_items(
    labels: &[String],
    variants: &[String],
    value: Option<&Value>,
) -> (Vec<String>, Option<usize>) {
    let mut items = labels.to_vec();
    match value {
        Some(Value::Enum(variant)) => {
            if let Some(index) = variants.iter().position(|candidate| candidate == variant) {
                (items, Some(index))
            } else {
                items.push(format!(
                    "Unknown ({})",
                    crate::display::humanize_slug(variant)
                ));
                let selected = items.len() - 1;
                (items, Some(selected))
            }
        }
        Some(Value::Int(number)) => {
            items.push(format!("Unknown ({number})"));
            let selected = items.len() - 1;
            (items, Some(selected))
        }
        _ => (items, (!variants.is_empty()).then_some(0)),
    }
}

fn has_master_detail_widget(field: &Field) -> bool {
    field.hints.widget.as_deref() == Some("master_detail")
}

fn fixed_ref_list(field: &Field) -> Option<(usize, String)> {
    let FieldType::List {
        item,
        min_items,
        max_items,
    } = &field.ty
    else {
        return None;
    };
    if min_items != max_items || *min_items == 0 {
        return None;
    }
    if !matches!(item.as_ref(), FieldType::Int { .. }) {
        return None;
    }
    let Some(FieldRef::Table(table)) = &field.element_reference else {
        return None;
    };
    Some((*min_items as usize, table.clone()))
}

fn struct_item_fields(field: &Field) -> Option<Vec<Field>> {
    let FieldType::List { item, .. } = &field.ty else {
        return None;
    };
    let FieldType::Struct(fields) = item.as_ref() else {
        return None;
    };
    Some(
        fields
            .iter()
            .filter(|field| !hidden_field(field, false))
            .cloned()
            .collect(),
    )
}

fn column_for_struct_field(field: &Field) -> GridColumnSpec {
    if let FieldType::List { item: inner, .. } = &field.ty
        && let Some((reference_field, amount_field, target_table)) = nested_list_summary(inner)
    {
        return GridColumnSpec {
            field: None,
            label: field_label(field),
            ty: field.ty.clone(),
            reference: false,
            ref_table: None,
            quest_behavior: false,
            computed: Some(ComputedColumn::NestedListSummary {
                field: field.name.clone(),
                reference_field,
                amount_field,
                target_table,
            }),
            row_path: Vec::new(),
            slot: None,
        };
    }
    let label = if let Some(short) = field
        .hints
        .short_label
        .as_deref()
        .filter(|label| !label.is_empty())
    {
        short.to_owned()
    } else {
        field_label(field)
    };
    GridColumnSpec {
        field: Some(field.clone()),
        label,
        ty: field.ty.clone(),
        reference: field.reference.is_some(),
        ref_table: None,
        quest_behavior: false,
        computed: None,
        row_path: vec![RowPathStep::Field(field.name.clone())],
        slot: None,
    }
}

fn master_detail_columns(list_field: &Field, item_fields: &[Field]) -> Vec<GridColumnSpec> {
    let mut columns: Vec<GridColumnSpec> = Vec::new();
    if list_field.hints.columns.is_empty() {
        for field in item_fields {
            columns.push(column_for_struct_field(field));
        }
    } else {
        for name in &list_field.hints.columns {
            if let Some(field) = item_fields.iter().find(|field| field.name == *name) {
                columns.push(column_for_struct_field(field));
            }
        }
    }
    if item_fields
        .iter()
        .any(|field| field.roles.iter().any(|role| matches!(role, Role::Stat(_))))
    {
        columns.push(GridColumnSpec {
            field: None,
            label: "Stat requirements".to_owned(),
            ty: FieldType::String { max_length: 64 },
            reference: false,
            ref_table: None,
            quest_behavior: false,
            computed: Some(ComputedColumn::StatRequirementsSummary),
            row_path: Vec::new(),
            slot: None,
        });
    }
    if let Some(field) = item_fields
        .iter()
        .find(|field| fixed_ref_list(field).is_some())
    {
        let count = fixed_ref_list(field).map(|(count, _)| count).unwrap_or(0);
        columns.push(GridColumnSpec {
            field: None,
            label: "Required spells".to_owned(),
            ty: FieldType::Int {
                min: 0,
                max: count as i64,
            },
            reference: false,
            ref_table: None,
            quest_behavior: false,
            computed: Some(ComputedColumn::RefListCount {
                field: field.name.clone(),
            }),
            row_path: Vec::new(),
            slot: None,
        });
    }
    columns
}

const MAX_SLOT_COLUMNS: usize = 8;

/// A short fixed nested list of one or two simple fields is shown as slot
/// columns in the outer grid (for example four craft ingredient slots) rather
/// than as a separate nested grid.
fn slot_columns_for_field(field: &Field) -> Option<Vec<GridColumnSpec>> {
    let FieldType::List {
        item,
        min_items,
        max_items,
    } = &field.ty
    else {
        return None;
    };
    if min_items != max_items || *min_items == 0 || *min_items as usize > MAX_SLOT_COLUMNS {
        return None;
    }
    let slots = *min_items as usize;
    let FieldType::Struct(fields) = item.as_ref() else {
        return None;
    };
    let inner_fields: Vec<Field> = fields
        .iter()
        .filter(|field| !hidden_field(field, false))
        .cloned()
        .collect();
    if inner_fields.is_empty()
        || inner_fields.len() > 2
        || inner_fields
            .iter()
            .any(|field| matches!(field.ty, FieldType::List { .. } | FieldType::Struct(_)))
    {
        return None;
    }
    let item_field = inner_fields
        .iter()
        .find(|field| field.reference.is_some() || field.role(&Role::Ref))
        .cloned();
    let amount_field = inner_fields
        .iter()
        .find(|field| field.role(&Role::Amount))
        .or_else(|| {
            inner_fields.iter().find(|field| {
                matches!(field.ty, FieldType::Int { .. }) && item_field.as_ref() != Some(*field)
            })
        })
        .cloned();
    let short_label = |field: &Field| {
        field
            .hints
            .short_label
            .clone()
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| field_label(field))
    };
    let mut columns = Vec::with_capacity(slots * inner_fields.len());
    for slot in 0..slots {
        let prefix = vec![
            RowPathStep::Field(field.name.clone()),
            RowPathStep::Index(slot),
        ];
        for inner in &inner_fields {
            let is_item = item_field
                .as_ref()
                .is_some_and(|item| item.name == inner.name);
            let is_amount = amount_field
                .as_ref()
                .is_some_and(|amount| amount.name == inner.name);
            let label = if inner_fields.len() == 1 || is_item {
                format!("{} {}", field_label(inner), slot + 1)
            } else if is_amount {
                short_label(inner)
            } else {
                format!("{} {}", field_label(inner), slot + 1)
            };
            let mut row_path = prefix.clone();
            row_path.push(RowPathStep::Field(inner.name.clone()));
            columns.push(GridColumnSpec {
                field: Some(inner.clone()),
                label,
                ty: inner.ty.clone(),
                reference: inner.reference.is_some(),
                ref_table: None,
                quest_behavior: false,
                computed: None,
                row_path,
                slot: Some(SlotColumn {
                    prefix: prefix.clone(),
                    item_field: item_field.clone(),
                    amount_field: amount_field.clone(),
                    scope_fields: inner_fields.clone(),
                    is_item,
                    is_amount,
                }),
            });
        }
    }
    Some(columns)
}

fn is_slot_list_field(field: &Field) -> bool {
    slot_columns_for_field(field).is_some()
}

fn columns_for_item(list_field: &Field, item: &FieldType) -> (Vec<GridColumnSpec>, Vec<Field>) {
    match item {
        FieldType::Struct(fields) => {
            let item_fields: Vec<Field> = fields
                .iter()
                .filter(|field| !hidden_field(field, false))
                .cloned()
                .collect();
            let mut columns: Vec<GridColumnSpec> = Vec::new();
            for field in &item_fields {
                if matches!(field.ty, FieldType::List { .. }) {
                    if let Some(slot_columns) = slot_columns_for_field(field) {
                        columns.extend(slot_columns);
                        continue;
                    }
                    if let FieldType::List { item: inner, .. } = &field.ty
                        && let Some((reference_field, amount_field, target_table)) =
                            nested_list_summary(inner)
                    {
                        columns.push(GridColumnSpec {
                            field: None,
                            label: field_label(field),
                            ty: field.ty.clone(),
                            reference: false,
                            ref_table: None,
                            quest_behavior: false,
                            computed: Some(ComputedColumn::NestedListSummary {
                                field: field.name.clone(),
                                reference_field,
                                amount_field,
                                target_table,
                            }),
                            row_path: Vec::new(),
                            slot: None,
                        });
                        continue;
                    }
                }
                columns.push(GridColumnSpec {
                    field: Some(field.clone()),
                    label: field_label(field),
                    ty: field.ty.clone(),
                    reference: field.reference.is_some(),
                    ref_table: None,
                    quest_behavior: false,
                    computed: None,
                    row_path: vec![RowPathStep::Field(field.name.clone())],
                    slot: None,
                });
            }
            if let Some(rate_field) = drop_rate_field(&item_fields) {
                columns.push(GridColumnSpec {
                    field: None,
                    label: "Chance".to_owned(),
                    ty: FieldType::String { max_length: 32 },
                    reference: false,
                    ref_table: None,
                    quest_behavior: false,
                    computed: Some(ComputedColumn::DropRatePercent {
                        field: rate_field.name.clone(),
                    }),
                    row_path: Vec::new(),
                    slot: None,
                });
                columns.push(GridColumnSpec {
                    field: None,
                    label: "Simulated".to_owned(),
                    ty: FieldType::String { max_length: 32 },
                    reference: false,
                    ref_table: None,
                    quest_behavior: false,
                    computed: Some(ComputedColumn::SimulatedDropPercent),
                    row_path: Vec::new(),
                    slot: None,
                });
            }
            (columns, item_fields)
        }
        other => {
            let ref_table = match &list_field.element_reference {
                Some(FieldRef::Table(table)) => Some(table.clone()),
                _ => None,
            };
            let quest_behavior =
                eostudio_core::quest::is_quest_behavior(&list_field.roles, ref_table.as_deref());
            let label = if ref_table.is_some() {
                field_label(list_field)
            } else {
                "Value".to_owned()
            };
            (
                vec![GridColumnSpec {
                    field: None,
                    label,
                    ty: other.clone(),
                    reference: ref_table.is_some(),
                    ref_table,
                    quest_behavior,
                    computed: None,
                    row_path: Vec::new(),
                    slot: None,
                }],
                Vec::new(),
            )
        }
    }
}

fn nested_list_summary(inner: &FieldType) -> Option<(String, Option<String>, String)> {
    let FieldType::Struct(fields) = inner else {
        return None;
    };
    let reference_field = fields
        .iter()
        .find(|field| field.role(&Role::Ref) && field.reference.is_some())
        .or_else(|| {
            fields
                .iter()
                .find(|field| matches!(field.reference, Some(FieldRef::Table(_))))
        })?;
    let FieldRef::Table(table) = reference_field.reference.as_ref()? else {
        return None;
    };
    let amount_field = fields
        .iter()
        .find(|field| field.role(&Role::Amount))
        .or_else(|| {
            fields.iter().find(|field| {
                matches!(field.ty, FieldType::Int { .. })
                    && !field.role(&Role::Ref)
                    && field.reference.is_none()
            })
        })
        .map(|field| field.name.clone());
    Some((reference_field.name.clone(), amount_field, table.clone()))
}

const MD_LIST_BUTTON_WIDTH: i32 = 70;
const MD_LIST_BUTTON_GAP: i32 = 6;

#[allow(clippy::too_many_arguments)]
fn build_master_detail_page(
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    project: &Project,
    schema: &Schema,
    record: &Record,
    page_index: usize,
    field: &Field,
) {
    let container = editor.tab_layouts[page_index].container;
    let list_path = FieldPath::new(&field.name);
    let item_fields = struct_item_fields(field).unwrap_or_default();
    let columns = master_detail_columns(field, &item_fields);
    let rows = match record.get(&field.name) {
        Some(Value::List(rows)) => rows.clone(),
        _ => Vec::new(),
    };
    let has_rows = !rows.is_empty();
    let selected = Rc::new(Cell::new(if has_rows { 0 } else { usize::MAX }));
    let initial_row = rows
        .first()
        .and_then(|row| match row {
            Value::Struct(record) => Some(record.clone()),
            _ => None,
        })
        .unwrap_or_default();

    // Left: the list table.
    let list_group = ui.add(
        container,
        GroupBox::new(field_label(field)).bounds(0, 0, 400, 300),
    );
    let source = GridPathSource::Fixed(list_path.clone());
    let grid = build_list_grid(
        ui,
        list_group,
        doc_key,
        &source,
        Some(schema),
        &columns,
        22,
        200,
    );
    ui[grid].set_accessible_name(field_label(field));
    let list_buttons = if fixed_list_len(&field.ty).is_some() {
        Vec::new()
    } else {
        let mut button = |caption: &str, hint: &str, message: EditorMsg| {
            ui.add(
                list_group,
                Button::new(caption)
                    .with_hint(hint)
                    .bounds(0, 0, MD_LIST_BUTTON_WIDTH, 21)
                    .on_click(Msg::Editor(message)),
            )
        };
        vec![
            button(
                "&Add",
                "Add a row",
                EditorMsg::AddRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                },
            ),
            button(
                "&Remove",
                "Remove the selected rows (Delete)",
                EditorMsg::RemoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                },
            ),
            button(
                "&Up",
                "Move the selected rows up (Alt+Up)",
                EditorMsg::MoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                    delta: -1,
                },
            ),
            button(
                "&Down",
                "Move the selected rows down (Alt+Down)",
                EditorMsg::MoveRow {
                    doc: doc_key.clone(),
                    path: list_path.clone(),
                    delta: 1,
                },
            ),
        ]
    };
    editor.grids.insert(
        list_path.clone(),
        GridBinding {
            grid,
            path: list_path.clone(),
            schema_table: schema.table.clone(),
            item_fields: item_fields.clone(),
            columns: columns.clone(),
            user_widths: Rc::new(RefCell::new(BTreeSet::new())),
            cell_icons: RefCell::new(Vec::new()),
            parent: None,
            tab_index: page_index,
            fixed_len: None,
            summary: None,
            simulated: RefCell::new(None),
            errors: RefCell::new(BTreeMap::new()),
        },
    );

    // Right: generated detail form for the selected row.
    let group_name = field.hints.group.clone().unwrap_or_default();
    let group_hints = schema.group(&group_name);
    let detail_title = group_hints
        .and_then(|group| group.detail_label.clone())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| field_label(field));
    let detail_help_text = group_hints
        .and_then(|group| group.detail_help.clone().or_else(|| group.help.clone()))
        .or_else(|| field.hints.help.clone())
        .unwrap_or_default();
    let detail_group = ui.add(
        container,
        GroupBox::new(detail_title).bounds(0, 0, 340, 300),
    );
    let detail_help = ui.add(
        detail_group,
        Label::new(detail_help_text)
            .word_wrap(true)
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(8, 20, 300, 28),
    );

    let identity_name = columns
        .iter()
        .find_map(|column| column.field.as_ref().map(|field| field.name.clone()))
        .or_else(|| {
            field
                .hints
                .columns
                .first()
                .cloned()
                .filter(|name| item_fields.iter().any(|field| field.name == *name))
        });
    let mut detail_cells = Vec::new();
    let mut detail_lists = Vec::new();
    let mut detail_names = Vec::new();
    for item_field in &item_fields {
        if identity_name.as_deref() == Some(item_field.name.as_str()) {
            continue;
        }
        if let Some((slots, table)) = fixed_ref_list(item_field) {
            let path_for_button = list_path.clone();
            let field_name = item_field.name.clone();
            let count = ref_list_count_at(&initial_row, &field_name);
            let caption = format!("{} ({count})…", field_label(item_field));
            let hint = field_help(item_field);
            let button = ui.add(
                detail_group,
                Button::new(caption)
                    .with_hint(if hint.is_empty() {
                        format!("Edit the {slots} {} slots", field_label(item_field))
                    } else {
                        hint
                    })
                    .bounds(8, 0, 200, 23)
                    .on_click(Msg::Editor(EditorMsg::OpenRefList {
                        doc: doc_key.clone(),
                        list_path: path_for_button,
                        field_name,
                        // Resolved when clicked so the dialog edits the selected row.
                        row: usize::MAX,
                    })),
            );
            let _ = table;
            detail_lists.push(RefListFieldUi {
                field: item_field.clone(),
                button,
                max_slots: slots,
            });
            continue;
        }
        if matches!(item_field.ty, FieldType::List { .. } | FieldType::Struct(_)) {
            continue;
        }
        let path_source = FieldPathSource::Dynamic {
            list_path: list_path.clone(),
            field_name: item_field.name.clone(),
            row: selected.clone(),
        };
        let cell = build_scalar_cell_with_path(
            ui,
            detail_group,
            doc_key,
            editor,
            project,
            Some(schema),
            &schema.table,
            &FieldPath::default(),
            path_source,
            &item_fields,
            item_field,
            &initial_row,
            &initial_row,
            true,
        );
        editor.field_tabs.insert(cell.path.clone(), page_index);
        detail_names.push(item_field.name.clone());
        detail_cells.push(cell);
    }

    editor.master_details.insert(
        list_path.clone(),
        MasterDetailUi {
            page_index,
            list_path: list_path.clone(),
            list_group,
            list_grid: grid,
            list_buttons,
            detail_group,
            detail_help,
            detail_cells,
            detail_lists,
            selected_row: selected,
            bound_row: Cell::new(0),
            detail_names,
        },
    );
    editor.tab_layouts[page_index].master_detail = Some(list_path.clone());
    editor.field_tabs.insert(list_path, page_index);
    let _ = &editor.tab_layouts[page_index].scroll;
}

/// Gives a page whose sections are all single lists (for example a shop's
/// Trades and Crafts) the section indices its already-created tab strip uses
/// when the window is too narrow to show them side by side.
fn prepare_section_tabs(_ui: &mut Ui<Msg>, editor: &mut RecordEditor, _doc_key: &DocKey) {
    for tab_index in 0..editor.tab_layouts.len() {
        let tab = &mut editor.tab_layouts[tab_index];
        if tab.master_detail.is_some() || tab.stat_curve || tab.sections.len() < 2 {
            tab.section_tab_indices.clear();
            continue;
        }
        let Some(indices) = tab
            .sections
            .iter()
            .enumerate()
            .map(|(index, section)| {
                (section.items.len() == 1 && matches!(section.items[0], TabItem::List(_)))
                    .then_some(index)
            })
            .collect::<Option<Vec<usize>>>()
        else {
            tab.section_tab_indices.clear();
            continue;
        };
        tab.section_tab_indices = indices;
        tab.active_section_tab.set(0);
    }
}

/// Builds the generated record editor inside the dock document's root panel.
#[allow(clippy::too_many_arguments)]
pub fn build_record_editor(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    doc_key: &DocKey,
    target: &RecordRef,
    project: &Project,
    refs: &RefIndex,
    thumbs: Option<&ThumbService>,
    bitmaps: Option<&AppBitmapSource>,
) -> RecordEditor {
    let header = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, FALLBACK_WIDTH, 80),
    );
    let help_pane = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::None)
            .bounds(0, 0, FALLBACK_WIDTH, HELP_STRIP_HEIGHT),
    );
    let window_color = ui.scheme().window;
    let help_background = ui.add(
        help_pane,
        Canvas::new()
            .align(Align::Client)
            .color(window_color)
            .bounds(0, 0, FALLBACK_WIDTH, HELP_STRIP_HEIGHT),
    );
    let help_title_label = ui.add(
        help_pane,
        Label::new("")
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(10, 2, 80, 14),
    );
    let help_body_label = ui.add(
        help_pane,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(false)
            .bounds(10, 2, FALLBACK_WIDTH - 40, 26),
    );
    let help_toggle = ui.add(
        help_pane,
        Button::new("-")
            .with_accessible_name("Toggle help")
            .with_hint("Collapse or expand help")
            .bounds(FALLBACK_WIDTH - 28, 2, 18, 16)
            .on_click(Msg::Editor(EditorMsg::ToggleHelp {
                doc: doc_key.clone(),
            })),
    );
    let identity = ui.add(
        header,
        GroupBox::new("Record")
            .with_hint(format!("Key: {}", target.key))
            .anchors(Anchors::LEFT | Anchors::TOP)
            .bounds(0, 0, 200, 80),
    );
    let references = build_references_list(
        ui,
        identity,
        doc_key,
        project,
        refs,
        &target.table,
        &target.key,
        thumbs,
    );
    let schema_opt = project.schema(&target.table).cloned();
    let record_opt = project
        .tables
        .get(&target.table)
        .and_then(|records| records.get(&target.key))
        .cloned();
    let has_class_curve = schema_opt
        .as_ref()
        .is_some_and(stat_curve::is_class_curve_schema);
    let uses_tabs = has_class_curve
        || schema_opt
            .as_ref()
            .is_some_and(|schema| schema_uses_tabs(project, target, schema));
    let pages = if uses_tabs {
        Some(
            ui.add(
                root,
                PageControl::new()
                    .ctrl_tab_pages(false)
                    .with_accessible_name("Record tabs")
                    .align(Align::None)
                    .on_change({
                        let doc = doc_key.clone();
                        move |index| {
                            Msg::Editor(EditorMsg::TabSelected {
                                doc: doc.clone(),
                                index,
                            })
                        }
                    }),
            ),
        )
    } else {
        None
    };
    // A hidden anchored canvas reports every root width or height change, even while
    // the document tab is inactive. A large base size keeps its laid-out size strictly
    // larger than any parent shrink, so anchored clamping never hides a resize.
    let probe_doc = doc_key.clone();
    ui.add(
        root,
        Canvas::new()
            .visible(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .bounds(0, 0, 1_000_000, 1_000_000)
            .on_resize(move |_size| {
                Msg::Editor(EditorMsg::Resize {
                    doc: probe_doc.clone(),
                    width: 0,
                })
            }),
    );
    let placeholder_scroll = ui.add(root, ScrollBox::new().visible(false).bounds(0, 0, 1, 1));
    let mut editor = RecordEditor {
        target: target.clone(),
        scroll: placeholder_scroll,
        root,
        pages,
        header,
        preview_host: None,
        help_pane,
        help_background,
        help_title_label,
        help_body_label,
        help_toggle,
        help_expanded: Cell::new(true),
        help_height: Cell::new(HELP_STRIP_HEIGHT),
        references,
        stat_curve: None,
        fields: BTreeMap::new(),
        field_order: Vec::new(),
        grids: BTreeMap::new(),
        gfx_picker_buttons: BTreeMap::new(),
        gfx_browse_buttons: BTreeMap::new(),
        gfx_fields: BTreeMap::new(),
        preview: None,
        bitmaps: bitmaps.cloned(),
        active_tab: 0,
        arena: None,
        help_title: RefCell::new(String::new()),
        help_body: RefCell::new(String::new()),
        width: Cell::new(FALLBACK_WIDTH),
        height: Cell::new(0),
        preview_height: 0,
        header_layout: HeaderLayout {
            group: identity,
            cells: Vec::new(),
        },
        tab_layouts: Vec::new(),
        hints: BTreeMap::new(),
        field_meta: BTreeMap::new(),
        field_tabs: BTreeMap::new(),
        range_visible: BTreeMap::new(),
        master_details: BTreeMap::new(),
        ref_list_modal: None,
        references_revision: project.revision(),
        field_errors: BTreeMap::new(),
        field_error_texts: BTreeMap::new(),
        tab_memory: BTreeMap::new(),
        initial_focus_done: Cell::new(false),
    };
    let is_arena_table = target.table == "arenas"
        && schema_opt.as_ref().is_some_and(|schema| {
            schema
                .fields
                .iter()
                .any(|field| field.role(&Role::ArenaPlaces))
        });
    if is_arena_table && let Some(source) = bitmaps {
        let arena =
            crate::arena_doc::build_ui(ui, root, doc_key.clone(), target.clone(), project, source);
        let path = FieldPath::new(&arena.fields.map);
        editor.fields.insert(
            path.clone(),
            FieldBinding::Ref {
                field: arena.map_field.clone(),
            },
        );
        editor.field_order.push(path);
        editor.arena = Some(Box::new(arena));
        let description = schema_opt
            .as_ref()
            .and_then(|schema| schema.description.clone())
            .unwrap_or_default();
        *editor.help_title.borrow_mut() = "Arenas".to_owned();
        *editor.help_body.borrow_mut() = description;
        refresh_record_editor(ui, &mut editor, project, thumbs);
        layout_editor(ui, &mut editor, FALLBACK_WIDTH);
        return editor;
    }
    if let (Some(schema), Some(record)) = (schema_opt.clone(), record_opt) {
        {
            let ordered = ordered_fields(&schema);
            let header_fields: Vec<Field> = ordered
                .iter()
                .filter(|field| !hidden_field(field, false) && tab_is_header(field))
                .cloned()
                .collect();

            let has_preview =
                matches!(target.table.as_str(), "npcs" | "items" | "spells") && bitmaps.is_some();
            let preview_host = if has_preview {
                let host = ui.add(
                    header,
                    ScrollBox::new()
                        .anchors(Anchors::LEFT | Anchors::TOP)
                        .bounds(0, 0, PREVIEW_HOST_WIDTH, 200),
                );
                let (preview, next_y) = preview::build_preview(
                    ui,
                    host,
                    doc_key,
                    &target.table,
                    &target.key,
                    project,
                    &record,
                    bitmaps,
                    0,
                );
                editor.preview = preview;
                editor.preview_height = next_y;
                Some(host)
            } else {
                None
            };
            editor.preview_host = preview_host;
            let identity = editor.header_layout.group;

            for field in &header_fields {
                let path = FieldPath::default().field(&field.name);
                let cell = build_scalar_cell(
                    ui,
                    identity,
                    doc_key,
                    &mut editor,
                    project,
                    Some(&schema),
                    &schema.table,
                    &FieldPath::default(),
                    path,
                    field,
                    &record,
                    &record,
                );
                editor.header_layout.cells.push(cell);
            }

            let table_no_tabs = !uses_tabs;
            let mut scalar_pages: Vec<PageSpec> = Vec::new();
            let mut list_pages: Vec<PageSpec> = Vec::new();
            let ensure_page = |scalar_pages: &mut Vec<PageSpec>, caption: String| {
                if !scalar_pages.iter().any(|page| page.caption == caption) {
                    let description = schema
                        .description
                        .clone()
                        .unwrap_or_else(|| format!("{caption} fields for {}.", schema.table));
                    scalar_pages.push(PageSpec {
                        caption,
                        description,
                        scalar_tab: true,
                        master_detail: None,
                        sections: Vec::new(),
                    });
                }
            };
            for field in &ordered {
                if hidden_field(field, false) || tab_is_header(field) {
                    continue;
                }
                if matches!(field.ty, FieldType::List { .. }) {
                    let caption = if table_no_tabs {
                        "General".to_owned()
                    } else {
                        field_tab_caption(field, &ordered, false)
                    };
                    let description = field
                        .hints
                        .help
                        .clone()
                        .or_else(|| schema.description.clone())
                        .unwrap_or_default();
                    if has_master_detail_widget(field) {
                        list_pages.push(PageSpec {
                            caption,
                            description,
                            scalar_tab: false,
                            master_detail: Some(field.clone()),
                            sections: Vec::new(),
                        });
                        continue;
                    }
                    if table_no_tabs || scalar_pages.iter().any(|page| page.caption == caption) {
                        ensure_page(&mut scalar_pages, caption.clone());
                        let page = scalar_pages
                            .iter_mut()
                            .find(|page| page.caption == caption)
                            .expect("ensured page");
                        let section_caption = field_section_caption(field);
                        if let Some(section) = page
                            .sections
                            .iter_mut()
                            .find(|section| section.caption == section_caption)
                        {
                            section.fields.push(field.clone());
                        } else {
                            page.sections.push(SectionSpec {
                                caption: section_caption,
                                fields: vec![field.clone()],
                            });
                        }
                    } else {
                        list_pages.push(PageSpec {
                            caption: caption.clone(),
                            description,
                            scalar_tab: false,
                            master_detail: None,
                            sections: vec![SectionSpec {
                                caption,
                                fields: vec![field.clone()],
                            }],
                        });
                    }
                } else {
                    let caption = if table_no_tabs {
                        "General".to_owned()
                    } else {
                        scalar_tab_caption(field, &ordered, false)
                    };
                    let section_caption = field_section_caption(field);
                    ensure_page(&mut scalar_pages, caption.clone());
                    let page = scalar_pages
                        .iter_mut()
                        .find(|page| page.caption == caption)
                        .expect("ensured page");
                    if let Some(section) = page
                        .sections
                        .iter_mut()
                        .find(|section| section.caption == section_caption)
                    {
                        section.fields.push(field.clone());
                    } else {
                        page.sections.push(SectionSpec {
                            caption: section_caption,
                            fields: vec![field.clone()],
                        });
                    }
                }
            }
            scalar_pages.sort_by_key(|page| tab_rank(&schema.table, &page.caption));
            for page in &mut scalar_pages {
                page.sections.sort_by_key(
                    |section| {
                        if section.caption == "General" { 0 } else { 1 }
                    },
                );
            }
            let mut page_specs = scalar_pages;
            page_specs.extend(list_pages);
            for spec in page_specs {
                let page_index = create_page(
                    ui,
                    doc_key,
                    &mut editor,
                    &spec.caption,
                    spec.description,
                    spec.scalar_tab,
                );
                if let Some(field) = spec.master_detail.clone() {
                    build_master_detail_page(
                        ui,
                        doc_key,
                        &mut editor,
                        project,
                        &schema,
                        &record,
                        page_index,
                        &field,
                    );
                    continue;
                }
                for section_spec in spec.sections {
                    let group_hints = schema.group(&section_spec.caption);
                    let section_index = add_section(
                        ui,
                        &mut editor,
                        page_index,
                        &section_spec.caption,
                        group_hints.and_then(|group| group.help.as_deref()),
                        &schema.table,
                        &section_spec.caption,
                    );
                    let group = editor.tab_layouts[page_index].sections[section_index].group;
                    for field in section_spec.fields {
                        let path = FieldPath::default().field(&field.name);
                        match &field.ty {
                            FieldType::List { item, .. } => {
                                let value = record.get(&field.name);
                                let cell = build_list_cell(
                                    ui,
                                    group,
                                    doc_key,
                                    &mut editor,
                                    Some(&schema),
                                    &schema.table,
                                    &path,
                                    &field,
                                    item,
                                    value,
                                    page_index,
                                );
                                editor.tab_layouts[page_index].sections[section_index]
                                    .items
                                    .push(TabItem::List(cell));
                                editor.field_tabs.insert(path, page_index);
                            }
                            _ => {
                                let cell = build_scalar_cell(
                                    ui,
                                    group,
                                    doc_key,
                                    &mut editor,
                                    project,
                                    Some(&schema),
                                    &schema.table,
                                    &FieldPath::default(),
                                    path.clone(),
                                    &field,
                                    &record,
                                    &record,
                                );
                                editor.tab_layouts[page_index].sections[section_index]
                                    .items
                                    .push(TabItem::Scalar(cell));
                                editor.field_tabs.insert(path, page_index);
                            }
                        }
                    }
                }
            }
        }

        let condition_record = project
            .tables
            .get(&target.table)
            .and_then(|records| records.get(&target.key))
            .cloned()
            .unwrap_or_default();
        let attached_schemas: Vec<Schema> = project
            .attached_schemas(&target.table)
            .into_iter()
            .cloned()
            .collect();
        for attached_schema in attached_schemas {
            let mut records = project
                .attached
                .get(&attached_schema.table)
                .and_then(|owners| owners.get(&target.key))
                .cloned()
                .unwrap_or_default();
            if records.is_empty() {
                let Some(default) = eostudio_core::edit::default_attached_record(
                    project,
                    &target.table,
                    &target.key,
                    &attached_schema.table,
                ) else {
                    continue;
                };
                records.push(default);
            }
            let attached_ordered = ordered_fields(&attached_schema);
            let list_field = attached_ordered.iter().find(|field| {
                matches!(field.ty, FieldType::List { .. }) && !hidden_field(field, true)
            });
            let caption = list_field
                .map(|field| field_tab_caption(field, &attached_ordered, true))
                .unwrap_or_else(|| humanize_name(&attached_schema.table));
            let description = list_field
                .and_then(|field| field.hints.help.clone())
                .or_else(|| attached_schema.description.clone())
                .unwrap_or_default();
            let page_index = create_page(ui, doc_key, &mut editor, &caption, description, false);
            let group_name = list_field
                .and_then(|field| field.hints.group.clone())
                .unwrap_or_default();
            let group_help = attached_schema
                .group(&group_name)
                .and_then(|group| group.help.as_deref());
            let list_only = attached_schema
                .fields
                .iter()
                .filter(|field| !hidden_field(field, true))
                .all(|field| matches!(field.ty, FieldType::List { .. }));
            let section_caption = if list_only { caption.as_str() } else { "" };
            let section_index = add_section(
                ui,
                &mut editor,
                page_index,
                section_caption,
                group_help,
                &attached_schema.table,
                &group_name,
            );
            let group = editor.tab_layouts[page_index].sections[section_index].group;
            for (row_index, attached_record) in records.iter().enumerate() {
                let base = FieldPath::new(&attached_schema.table).index(row_index);
                for field in &attached_schema.fields {
                    if hidden_field(field, true) {
                        continue;
                    }
                    let path = base.field(&field.name);
                    match &field.ty {
                        FieldType::List { item, .. } => {
                            let value = attached_record.get(&field.name);
                            let cell = build_list_cell(
                                ui,
                                group,
                                doc_key,
                                &mut editor,
                                Some(&attached_schema),
                                &attached_schema.table,
                                &path,
                                field,
                                item,
                                value,
                                page_index,
                            );
                            editor.tab_layouts[page_index].sections[section_index]
                                .items
                                .push(TabItem::List(cell));
                            editor.field_tabs.insert(path, page_index);
                        }
                        _ => {
                            let cell = build_scalar_cell(
                                ui,
                                group,
                                doc_key,
                                &mut editor,
                                project,
                                Some(&attached_schema),
                                &attached_schema.table,
                                &base,
                                path.clone(),
                                field,
                                attached_record,
                                &condition_record,
                            );
                            editor.tab_layouts[page_index].sections[section_index]
                                .items
                                .push(TabItem::Scalar(cell));
                            editor.field_tabs.insert(path, page_index);
                        }
                    }
                }
            }
        }
    }

    if editor.tab_layouts.is_empty() {
        let description = project
            .schema(&target.table)
            .and_then(|schema| schema.description.clone())
            .unwrap_or_default();
        create_page(ui, doc_key, &mut editor, "General", description, true);
    }
    if has_class_curve {
        let max_level = project.formulas.max_level.max(1);
        let description = format!(
            "Read-only derived damage, accuracy, evade, armor, HP, TP and SP over levels 1\u{2013}{max_level}, evaluated with the project's formulas."
        );
        let page_index = create_page(ui, doc_key, &mut editor, "Stat Curve", description, false);
        editor.tab_layouts[page_index].stat_curve = true;
        let container = editor.tab_layouts[page_index].container;
        let curve = stat_curve::build_curve_tab(
            ui,
            container,
            doc_key,
            &target.table,
            &target.key,
            project,
        );
        editor.stat_curve = Some(curve);
    }
    if let Some(first) = editor.tab_layouts.first() {
        editor.scroll = first.scroll;
    }
    prepare_section_tabs(ui, &mut editor, doc_key);
    refresh_record_editor(ui, &mut editor, project, thumbs);
    layout_editor(ui, &mut editor, FALLBACK_WIDTH);
    editor
}

/// Collapses or expands the compact bottom help strip.
pub fn toggle_help(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    editor.help_expanded.set(!editor.help_expanded.get());
    let width = editor.width.get();
    layout_editor(ui, editor, width);
}

fn graphic_button_width(editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    if let Some(gfx) = editor.gfx_fields.get(&cell.path) {
        let image_width = gfx.image_size.get().0.max(16);
        (image_width + GRAPHIC_BUTTON_PADDING)
            .clamp(GRAPHIC_BUTTON_MIN_WIDTH, GRAPHIC_BUTTON_MAX_WIDTH)
    } else if cell.picker.is_some() {
        22
    } else {
        0
    }
}

fn graphic_button_height(editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    if editor
        .gfx_fields
        .get(&cell.path)
        .is_some_and(|gfx| gfx.visible.get())
    {
        GRAPHIC_BUTTON_HEIGHT
    } else {
        21
    }
}

fn cell_row_height(_ui: &Ui<Msg>, editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    if editor
        .gfx_fields
        .get(&cell.path)
        .is_some_and(|gfx| gfx.visible.get())
    {
        GRAPHIC_ROW_HEIGHT
    } else {
        ROW_HEIGHT
    }
}

fn scalar_range_width(ui: &Ui<Msg>, cell: &ScalarCell) -> i32 {
    cell.range
        .map(|handle| ui.text_size(ui[handle].caption(), false).width + 2)
        .unwrap_or(0)
}

fn cell_trailing_width(ui: &Ui<Msg>, editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    let mut width = 0;
    if cell.picker.is_some_and(|_| {
        editor
            .gfx_fields
            .get(&cell.path)
            .is_some_and(|gfx| gfx.visible.get())
    }) {
        width += 4 + graphic_button_width(editor, cell) + 4 + GRAPHIC_BROWSE_WIDTH;
    }
    if cell.coord_pick.is_some_and(|pick| ui[pick].is_visible()) {
        width += 4 + coord_picker::COORD_BUTTON_WIDTH;
        if cell.action_link.is_some_and(|link| ui[link].is_visible()) {
            width += 4 + LINK_WIDTH;
        }
    } else if cell.action_link.is_some_and(|link| ui[link].is_visible()) {
        width += 4 + LINK_WIDTH;
    }
    if cell.unit.is_some_and(|unit| ui[unit].is_visible()) {
        width += 4 + UNIT_WIDTH;
    }
    if cell.range.is_some_and(|range| ui[range].is_visible()) {
        width += 4 + scalar_range_width(ui, cell);
    }
    if ui[cell.error].is_visible() {
        width += 4 + ui.text_size(ui[cell.error].caption(), false).width + 2;
    }
    if cell.hint.is_some_and(|hint| ui[hint].is_visible()) {
        width += 4 + HINT_WIDTH;
    }
    width
}

fn cell_natural_input_width(editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    match editor.fields.get(&cell.path) {
        Some(FieldBinding::IntSpin { .. }) | Some(FieldBinding::IntEdit { .. }) => {
            spin_width_for_field(&cell.field)
        }
        Some(FieldBinding::Bool { .. }) | Some(FieldBinding::Checkbox { .. }) => {
            CHECKBOX_INPUT_WIDTH
        }
        // The framed reference field's focus/drop span is inset 2 px from the
        // frame, so ask for the 2 px border to keep a readable input area.
        Some(FieldBinding::Ref { .. }) => MIN_INPUT_WIDTH + 2,
        _ => MIN_INPUT_WIDTH,
    }
}

fn measured_label_width(ui: &Ui<Msg>, cell: &ScalarCell) -> i32 {
    let caption = ui[cell.label].caption().to_owned();
    ui.text_size(&caption, false).width + 2
}

/// Reflows and redraws every tab for the editor's new width.
fn layout_disabled_tab_overlays(ui: &mut Ui<Msg>, editor: &RecordEditor, header_height: i32) {
    if editor.pages.is_none() {
        return;
    }
    let metrics = ui.theme_metrics();
    let scheme = ui.scheme().clone();
    let mut x = metrics.tab_top;
    for tab in &editor.tab_layouts {
        if tab.sheet.is_none() {
            continue;
        }
        let caption = tab.caption.clone();
        let tab_width = ui.text_size(&caption, false).width + 2 * metrics.tab_pad;
        if let Some(overlay) = tab.disabled_overlay {
            if tab.enabled.get() {
                ui[overlay].set_visible(false);
            } else {
                let y = header_height + metrics.tab_top;
                let height = metrics.tab_height;
                ui[overlay].set_visible(true);
                ui[overlay].set_bounds(x, y, tab_width, height);
                let face = scheme.button_face;
                let highlight = scheme.button_highlight;
                let shadow = scheme.button_shadow;
                let gray = scheme.gray_text;
                let text_x = metrics.tab_pad;
                let text_y = ((height - 11) / 2).max(1);
                ui[overlay].draw(move |d| {
                    d.fill_rect(Rect::new(0, 0, tab_width, height), face);
                    d.line(Point::new(1, 0), Point::new(tab_width - 1, 0), highlight);
                    d.line(Point::new(0, 1), Point::new(0, height - 1), highlight);
                    d.line(
                        Point::new(tab_width - 1, 1),
                        Point::new(tab_width - 1, height - 1),
                        shadow,
                    );
                    d.line(
                        Point::new(1, height - 1),
                        Point::new(tab_width - 1, height - 1),
                        shadow,
                    );
                    d.text(Point::new(text_x, text_y), caption.clone(), gray);
                });
            }
        }
        x += tab_width;
    }
}

/// Reflows the editor and redraws its scheme-colored pieces after a theme or
/// color scheme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    if let Some(curve) = editor.stat_curve.as_ref() {
        stat_curve::refresh_theme(ui, curve);
    }
    if let Some(arena) = editor.arena.as_deref_mut() {
        crate::arena_doc::refresh_theme(ui, arena);
    }
    for binding in editor.fields.values() {
        if let FieldBinding::Ref { field } = binding {
            ref_field::refresh_theme(ui, field);
        }
    }
    let width = editor.width.get().max(320);
    layout_editor(ui, editor, width);
}

pub fn layout_editor(ui: &mut Ui<Msg>, editor: &mut RecordEditor, width: i32) {
    layout_editor_in(ui, editor, width, None);
}

/// Lays the editor out at `width`, optionally told the available root height (for
/// example while its document tab is still hidden). In a very short window the preview
/// is hidden so the record fields and tabs remain reachable instead of being clipped.
pub fn layout_editor_in(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    width: i32,
    available_height: Option<i32>,
) {
    let width = width.max(320);
    editor.width.set(width);
    let measured_height = available_height
        .or_else(|| ui.widget_rect(editor.root).map(|rect| rect.height))
        .filter(|height| *height > 0);
    if let Some(height) = measured_height {
        editor.height.set(height);
    }
    let available_height = measured_height.or_else(|| {
        let height = editor.height.get();
        (height > 0).then_some(height)
    });

    // Header strip: the preview and the identity group sit side by side when
    // the Record group can keep at least MIN_RECORD_WIDTH; otherwise the
    // identity group drops below the preview at full width.
    let preview_w_available = editor
        .preview
        .as_ref()
        .map(RecordPreview::host_width)
        .unwrap_or(PREVIEW_HOST_WIDTH)
        .min(width);
    let original_preview_h = if let Some(preview) = editor.preview.as_ref() {
        preview.layout_at_width(ui, preview_w_available)
    } else {
        editor.preview_height
    };
    editor.preview_height = original_preview_h;
    let base_preview_h = editor
        .preview
        .as_ref()
        .map(RecordPreview::base_host_height)
        .unwrap_or(original_preview_h);
    let suppress_preview = original_preview_h > 0
        && width < PREVIEW_STACK_MIN_WIDTH
        && available_height.is_some_and(|height| height < base_preview_h + 200);
    if let Some(host) = editor.preview_host {
        ui[host].set_visible(!suppress_preview);
    }
    let hide_references = available_height.is_some_and(|height| height < 300);
    ui[editor.references.panel].set_visible(!hide_references);
    let tight_preview = original_preview_h > base_preview_h
        && available_height.is_some_and(|height| height < original_preview_h + 200);
    let preview_h = if suppress_preview {
        0
    } else if tight_preview {
        base_preview_h
    } else {
        original_preview_h
    };
    let preview_w = if preview_h > 0 {
        preview_w_available
    } else {
        0
    };
    let stack_threshold =
        (preview_w + MIN_RECORD_WIDTH + HEADER_RIGHT_MARGIN).max(PREVIEW_STACK_MIN_WIDTH);
    let stacked = preview_h > 0 && width < stack_threshold;
    let (identity_x, identity_w) = if preview_h > 0 && !stacked {
        (preview_w, (width - preview_w - HEADER_RIGHT_MARGIN).max(1))
    } else {
        (0, (width - HEADER_RIGHT_MARGIN).max(1))
    };
    let header_cells = editor.header_layout.cells.clone();
    let show_record_group = !header_cells.is_empty()
        || !editor.references.links.is_empty()
        || editor.references.attach_button.is_some();
    ui[editor.header_layout.group].set_visible(show_record_group);
    ui[editor.references.panel].set_visible(show_record_group && !hide_references);
    let header_label_widths: Vec<i32> = header_cells
        .iter()
        .map(|cell| measured_label_width(ui, cell).max(1))
        .collect();
    let header_label_width = header_label_widths.iter().copied().max().unwrap_or(0);
    let inner_identity_w = (identity_w - 2 * TAB_MARGIN).max(1);
    let cell_required_widths: Vec<i32> = header_cells
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            header_label_widths.get(index).copied().unwrap_or(0)
                + FIELD_GAP
                + cell_natural_input_width(editor, cell)
                + cell_trailing_width(ui, editor, cell)
        })
        .collect();
    let cell_required_sum: i32 = cell_required_widths.iter().sum();
    let header_required = cell_required_widths.iter().copied().max().unwrap_or(0);
    let all_in_one_required = if header_cells.is_empty() {
        0
    } else {
        cell_required_sum + HEADER_COLUMN_GAP * (header_cells.len() as i32 - 1)
    };
    let pad_bottom = if stacked {
        HEADER_PAD_BOTTOM_STACKED
    } else {
        HEADER_PAD_BOTTOM
    };
    let fields_y = if stacked {
        HEADER_FIELDS_Y_STACKED
    } else {
        HEADER_FIELDS_Y
    };

    // Put the references list to the right of the header fields when the
    // fields still fit in one row; otherwise stack it under them inside the
    // Record panel.
    let preferred_ref_w = (identity_w * 24 / 100)
        .clamp(160, 260)
        .min(inner_identity_w);
    let fields_width_side = inner_identity_w - REFERENCES_GAP - preferred_ref_w;
    let references_side = if header_cells.is_empty() {
        inner_identity_w >= 260
    } else {
        inner_identity_w >= 320
            && preferred_ref_w >= 160
            && fields_width_side >= all_in_one_required
    };
    let (fields_width, mut refs_x, mut refs_w) = if references_side {
        (
            fields_width_side.max(1),
            TAB_MARGIN + fields_width_side + REFERENCES_GAP,
            (inner_identity_w - fields_width_side - REFERENCES_GAP).max(1),
        )
    } else {
        (inner_identity_w, TAB_MARGIN, inner_identity_w)
    };
    let header_available = fields_width.max(1);
    let is_wide_header = |cell: &ScalarCell| matches!(cell.field.ty, FieldType::String { .. });
    // One compact row when every header field fits side by side.
    let mut placements: Vec<(usize, i32, usize, i32, i32)> = Vec::new();
    let mut header_row_count = 1usize;
    if !header_cells.is_empty() && all_in_one_required <= header_available {
        let mut widths = cell_required_widths.clone();
        let mut leftover = header_available - all_in_one_required;
        for (index, cell) in header_cells.iter().enumerate() {
            if !is_wide_header(cell) || leftover <= 0 {
                continue;
            }
            let natural = cell_natural_input_width(editor, cell);
            let grow = (HEADER_STRING_INPUT_MAX_WIDTH - natural)
                .max(0)
                .min(leftover);
            widths[index] += grow;
            leftover -= grow;
        }
        for (index, width) in widths.into_iter().enumerate() {
            placements.push((index, index as i32, 0, 1, width));
        }
    } else if !header_cells.is_empty() {
        let narrow_header_count = header_cells
            .iter()
            .filter(|cell| !is_wide_header(cell))
            .count()
            .max(1);
        let mut header_cols = 1;
        for candidate in (1..=narrow_header_count).rev() {
            let cell_w =
                (header_available - HEADER_COLUMN_GAP * (candidate as i32 - 1)) / candidate as i32;
            if cell_w >= header_required {
                header_cols = candidate;
                break;
            }
        }
        let cell_w = ((header_available - HEADER_COLUMN_GAP * (header_cols as i32 - 1))
            / header_cols as i32)
            .max(1);
        let mut row = 0usize;
        let mut col = 0i32;
        let header_cols_i32 = header_cols as i32;
        for (index, cell) in header_cells.iter().enumerate() {
            if is_wide_header(cell) {
                if col > 0 {
                    row += 1;
                    col = 0;
                }
                placements.push((index, 0, row, header_cols_i32, header_available));
                row += 1;
            } else {
                placements.push((index, col, row, 1, cell_w));
                col += 1;
                if col >= header_cols_i32 {
                    col = 0;
                    row += 1;
                }
            }
        }
        if col > 0 {
            row += 1;
        }
        header_row_count = row.max(1);
    }
    if references_side
        && !placements.is_empty()
        && placements.iter().all(|(_, _, row, _, _)| *row == 0)
    {
        // A short Record row (for example a class with only a Name field)
        // does not need its whole column: give the free width to Referenced by
        // so its rows read in full instead of being ellipsized.
        let used: i32 = placements
            .iter()
            .map(|(_, _, _, _, width)| *width)
            .sum::<i32>()
            + HEADER_COLUMN_GAP * (placements.len() as i32 - 1);
        let extra = (header_available - used).max(0);
        if extra > 0 {
            refs_w += extra;
            refs_x = (refs_x - extra).max(TAB_MARGIN);
        }
    }
    let mut header_metrics: Vec<(i32, i32)> = vec![(ROW_HEIGHT, 21); header_row_count];
    for (index, _, cell_row, _, _) in &placements {
        let cell = &header_cells[*index];
        let height = cell_row_height(ui, editor, cell);
        let metrics = &mut header_metrics[*cell_row];
        if editor
            .gfx_fields
            .get(&cell.path)
            .is_some_and(|gfx| gfx.visible.get())
        {
            let bottom = GRAPHIC_BUTTON_HEIGHT + (GRAPHIC_ROW_HEIGHT - GRAPHIC_BUTTON_HEIGHT) / 2;
            metrics.0 = height.max(GRAPHIC_ROW_HEIGHT).max(metrics.0);
            metrics.1 = bottom.max(metrics.1);
        } else {
            metrics.0 = metrics.0.max(height);
        }
    }
    let mut header_tops = Vec::with_capacity(header_metrics.len());
    let mut cursor_y = fields_y;
    for &(height, _) in &header_metrics {
        header_tops.push(cursor_y);
        cursor_y += height;
    }
    for (index, col, cell_row, span, placement_width) in &placements {
        let cell = &header_cells[*index];
        let x = if *span > 1 || *col == 0 {
            TAB_MARGIN
        } else {
            let mut x = TAB_MARGIN;
            for earlier in placements
                .iter()
                .filter(|(_, _, row, _, _)| row == cell_row)
            {
                if earlier.1 < *col {
                    x += earlier.4 + HEADER_COLUMN_GAP;
                }
            }
            x
        };
        let y = header_tops.get(*cell_row).copied().unwrap_or(fields_y);
        let row_height = header_metrics
            .get(*cell_row)
            .map(|(height, _)| *height)
            .unwrap_or(ROW_HEIGHT);
        let width = *placement_width;
        let label_width = header_label_widths
            .get(*index)
            .copied()
            .unwrap_or(header_label_width);
        layout_scalar_at(ui, editor, cell, x, y, width, label_width, row_height);
    }
    let fields_bottom = match (header_tops.last(), header_metrics.last()) {
        (Some(top), Some((_, bottom))) => top + bottom,
        _ => fields_y + 21,
    };
    let fields_required_height = fields_bottom + pad_bottom;
    // Size the references list to its rows (capped at five rows plus scrolling)
    // instead of reserving a fixed multi-row block: a record with no or one
    // reference keeps a compact header instead of an empty band.
    let refs_desired_height = references_panel_height(&editor.references);
    let (identity_height, refs_y_abs) = if !show_record_group {
        (0, fields_bottom)
    } else if hide_references {
        (fields_required_height, fields_bottom)
    } else if references_side {
        let refs_required =
            REFERENCES_HEADER_Y + refs_desired_height + REFERENCES_HEADER_PAD_BOTTOM;
        (
            fields_required_height.max(refs_required),
            REFERENCES_HEADER_Y,
        )
    } else {
        let refs_top = fields_bottom + 4;
        let refs_required = refs_top + refs_desired_height + REFERENCES_HEADER_PAD_BOTTOM;
        (fields_required_height.max(refs_required), refs_top)
    };
    let (header_height, group_y, group_height) = if !show_record_group {
        (preview_h, 0, 0)
    } else if stacked {
        (preview_h + identity_height, preview_h, identity_height)
    } else if preview_h > 0 && !suppress_preview {
        // The Preview group is inset 2 px inside its scroll box, so ending the
        // Record frame at the same height means using the preview content
        // height (host height less the scroll border) when that is taller.
        let frame_height = (preview_h - 2).max(identity_height);
        (preview_h.max(frame_height), 0, frame_height)
    } else {
        let height = preview_h.max(identity_height);
        (height, 0, height)
    };
    let header = editor.header;
    let header_group = editor.header_layout.group;
    ui[header].set_bounds(0, 0, width, header_height);
    ui[header_group].set_bounds(identity_x, group_y, identity_w, group_height);
    if let Some(preview_host) = editor.preview_host {
        let host_height = if stacked { preview_h } else { header_height };
        ui[preview_host].set_bounds(0, 0, preview_w, host_height);
    }
    let refs_available_height = group_height - refs_y_abs - REFERENCES_HEADER_PAD_BOTTOM;
    let refs_panel_height =
        refs_desired_height.min(refs_available_height.max(REFERENCES_MIN_PANEL_HEIGHT));
    layout_references_list(
        ui,
        &editor.references,
        refs_x,
        refs_y_abs,
        refs_w,
        refs_panel_height,
    );

    layout_disabled_tab_overlays(ui, editor, header_height);
    let help_height = help_strip_height(editor);
    editor.help_height.set(help_height);
    // Let each section fit as many compact label/control pairs per row as its
    // own width allows; the per-section loop falls back to fewer columns.
    let cols = 3;
    // The visible tab page's scroll box sets the height budget for list tabs.
    // When this runs before the first layout, fall back to the root panel size.
    let metrics = ui.theme_metrics();
    let tab_strip = if editor.pages.is_some() {
        metrics.tab_top + metrics.tab_height + 2 * metrics.tab_page_inset
    } else {
        0
    };
    let max_tab_height = available_height
        .filter(|height| *height > 80)
        .map(|height| (height - header_height - help_height - tab_strip - 4).max(60))
        .or_else(|| {
            editor
                .tab_layouts
                .get(editor.active_tab)
                .and_then(|tab| ui.widget_rect(tab.scroll))
                .filter(|rect| rect.height > 40)
                .map(|rect| rect.height - 4)
        })
        .unwrap_or(110);
    // A scroll box only takes the scroll-bar gutter from its page width while
    // its vertical scroll bar is really shown; tabs keep the full width when
    // their content fits.
    let scroll_border = 4;
    let scroll_bar = metrics.scrollbar_size.max(0);
    let page_inset = if editor.pages.is_some() {
        2 * metrics.tab_page_inset.max(0)
    } else {
        0
    };
    let full_content_width = (width - page_inset - scroll_border).max(120);
    let tab_count = editor.tab_layouts.len();
    for index in 0..tab_count {
        layout_tab(ui, editor, index, full_content_width, cols, max_tab_height);
        let overflows = editor
            .tab_layouts
            .get(index)
            .is_some_and(|tab| tab.content_height.get() > max_tab_height);
        if overflows {
            let content_width = (full_content_width - scroll_bar).max(120);
            layout_tab(ui, editor, index, content_width, cols, max_tab_height);
        }
    }
    if let Some(tab) = editor.tab_layouts.get(editor.active_tab) {
        editor.scroll = tab.scroll;
    }
    // Keep the help strip next to the form: short forms leave the strip right
    // below the content instead of stranding it at the bottom of a large
    // window; tall forms keep the full available page height and scroll.
    let root_height = ui
        .widget_rect(editor.root)
        .filter(|rect| rect.height > 80)
        .map(|rect| rect.height)
        .unwrap_or(header_height + help_height + max_tab_height + tab_strip + 4);
    let body_height = (root_height - header_height - help_height).max(60);
    if let Some(pages) = editor.pages {
        ui[pages].set_bounds(0, header_height, width, body_height);
    } else {
        let scroll = editor.scroll;
        ui[scroll].set_bounds(0, header_height, width, body_height);
    }
    // The field-help strip is a docked property-page description pane: it
    // stays anchored to the bottom edge of the editor while the tab body
    // (grids stretching, forms top-aligned) fills everything above it. When
    // there is nothing to describe, the strip takes no space at all.
    let help_y = (root_height - help_height).max(header_height);
    ui[editor.help_pane].set_visible(help_height > 0);
    ui[editor.help_pane].set_bounds(0, help_y, width, help_height.max(1));
    if let Some(arena) = editor.arena.as_mut() {
        let arena_top = header_height;
        let arena_height = (help_y - arena_top).max(180);
        ui[arena.root].set_bounds(0, arena_top, width, arena_height);
        crate::arena_doc::layout(ui, arena, width, arena_height);
    }
    update_help(ui, editor);
}

/// Height the description pane should occupy for the current title/body:
/// zero when there is nothing to show, expanded or collapsed otherwise.
fn help_strip_height(editor: &RecordEditor) -> i32 {
    let empty =
        editor.help_title.borrow().trim().is_empty() && editor.help_body.borrow().trim().is_empty();
    if empty {
        0
    } else if editor.help_expanded.get() {
        HELP_STRIP_HEIGHT
    } else {
        HELP_COLLAPSED_HEIGHT
    }
}

/// Natural and minimum widths of one grid column, from its header caption and
/// displayed cell text. Reference and string columns cap their desired width
/// at a sensible name width; `natural` is the uncapped text width so spare
/// space can go where text is cut.
struct GridColumnWidths {
    mins: Vec<i32>,
    desired: Vec<i32>,
    natural: Vec<i32>,
    flexible: Vec<bool>,
    free_text: Vec<bool>,
}

fn grid_column_widths(
    ui: &Ui<Msg>,
    grid: Handle<Grid<Msg>>,
    columns: &[GridColumnSpec],
) -> GridColumnWidths {
    let captions: Vec<String> = ui[grid]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    let rows = ui[grid].rows();
    let count = columns.len();
    let mut mins = vec![0i32; count];
    let mut desired = vec![0i32; count];
    let mut natural = vec![0i32; count];
    let mut flexible = vec![false; count];
    let mut free_text = vec![false; count];
    for col in 0..count {
        let caption = captions.get(col).map(String::as_str).unwrap_or("");
        let header_width = ui.text_size(caption, false).width + 14;
        let column = &columns[col];
        let decoration = if column.reference { 8 + 20 + 17 } else { 8 };
        let mut cell_width = 0;
        for row in 0..rows {
            let text = ui[grid].cell(row, col);
            if text.is_empty() {
                continue;
            }
            cell_width = cell_width.max(ui.text_size(&text, false).width + decoration);
        }
        let is_amount = column.slot.as_ref().is_some_and(|slot| slot.is_amount);
        let is_free_text = matches!(column.ty, FieldType::String { .. })
            && !column.reference
            && column.computed.is_none()
            && column.slot.is_none()
            && !column.field.as_ref().is_some_and(field_can_have_choice);
        free_text[col] = is_free_text;
        let raw = header_width.max(cell_width);
        let (min_width, cap) = if is_amount {
            (raw.max(1), raw.max(1))
        } else if column.reference {
            (86.max(header_width), 220)
        } else if is_free_text {
            (96.max(header_width), 230)
        } else if matches!(column.ty, FieldType::Enum { .. }) {
            (76.max(header_width), 230)
        } else if column.computed.is_some() {
            (54.max(header_width), 180)
        } else {
            (48.max(header_width), 150)
        };
        mins[col] = min_width;
        desired[col] = raw.clamp(min_width, cap.max(min_width));
        natural[col] = raw.max(min_width);
        flexible[col] = !is_amount
            && (column.reference
                || matches!(column.ty, FieldType::String { .. } | FieldType::Enum { .. }));
    }
    // The first reference (name) column stays at least as wide as every other
    // column's minimum so shrinking never makes a name column narrower than a
    // numeric or summary column.
    if columns.first().is_some_and(|column| column.reference) {
        let widest_other = mins.iter().skip(1).copied().max().unwrap_or(0);
        if mins[0] < widest_other {
            mins[0] = widest_other;
            desired[0] = desired[0].max(mins[0]);
            natural[0] = natural[0].max(mins[0]);
        }
    }
    GridColumnWidths {
        mins,
        desired,
        natural,
        flexible,
        free_text,
    }
}

/// Shrinks eligible columns towards their minimum widths until their total
/// falls by `target` (or they cannot shrink further).
fn shrink_widths(widths: &mut [i32], mins: &[i32], eligible: &[usize], target: i32) {
    let mut remaining = target;
    let mut cap_total: i32 = eligible
        .iter()
        .map(|&index| (widths[index] - mins[index]).max(0))
        .sum();
    let total_eligible = eligible.len();
    for (position, &index) in eligible.iter().enumerate() {
        if remaining <= 0 {
            break;
        }
        let cap = (widths[index] - mins[index]).max(0);
        if cap <= 0 {
            continue;
        }
        let share = if position + 1 == total_eligible {
            remaining.min(cap)
        } else if cap_total > 0 {
            ((cap as i64 * remaining as i64) / cap_total as i64) as i32
        } else {
            0
        }
        .min(cap)
        .min(remaining);
        widths[index] -= share;
        remaining -= share;
        cap_total -= cap;
    }
    // Rounding can leave one or two pixels; take them from any eligible column
    // that still has room.
    for &index in eligible.iter().rev() {
        if remaining <= 0 {
            break;
        }
        let cap = (widths[index] - mins[index]).max(0);
        let take = cap.min(remaining);
        widths[index] -= take;
        remaining -= take;
    }
}

/// Adds `amount` pixels across `cols` in proportion to `weights`.
fn grow_widths(widths: &mut [i32], cols: &[usize], weights: &[i32], amount: i32) {
    let mut remaining = amount.max(0);
    let mut weight_total: i64 = weights.iter().map(|&weight| i64::from(weight.max(0))).sum();
    for (position, (&col, &weight)) in cols.iter().zip(weights).enumerate() {
        if remaining <= 0 {
            break;
        }
        let weight = weight.max(0);
        let share = if position + 1 == cols.len() {
            remaining
        } else if weight_total > 0 {
            ((i64::from(remaining) * i64::from(weight) / weight_total) as i32).min(remaining)
        } else {
            0
        };
        widths[col] += share;
        remaining -= share;
        weight_total -= i64::from(weight);
    }
}

fn fit_record_grid_columns(
    ui: &mut Ui<Msg>,
    grid: Handle<Grid<Msg>>,
    grid_width: i32,
    grid_height: i32,
    path: &FieldPath,
    columns: &[GridColumnSpec],
    user_widths: &Rc<RefCell<BTreeSet<String>>>,
) {
    let count = ui[grid].columns().len();
    if count == 0 || count != columns.len() {
        return;
    }
    // Master-detail skill grids (with a stat requirement summary) keep the
    // original behaviour: natural widths, then spare width shared across all
    // columns so every column participates in the extra room.
    let distribute = columns.iter().any(|column| {
        matches!(
            column.computed,
            Some(ComputedColumn::StatRequirementsSummary)
        )
    });
    if distribute {
        let mut widths = vec![0i32; count];
        let captions: Vec<String> = ui[grid]
            .columns()
            .iter()
            .map(|c| c.caption().to_owned())
            .collect();
        let rows = ui[grid].rows();
        for (col, caption) in captions.iter().enumerate() {
            let header_width = ui.text_size(caption, false).width + 14;
            let decoration = if columns[col].reference {
                8 + 20 + 17
            } else {
                8
            };
            let mut cell_width = 0;
            for row in 0..rows {
                let text = ui[grid].cell(row, col);
                if text.is_empty() {
                    continue;
                }
                cell_width = cell_width.max(ui.text_size(&text, false).width + decoration);
            }
            widths[col] = header_width.max(cell_width);
        }
        for (col, column) in columns.iter().enumerate() {
            if matches!(
                column.computed,
                Some(ComputedColumn::StatRequirementsSummary)
            ) {
                widths[col] = widths[col].max(ui.text_size("INT 8, WIS 10", false).width + 8);
            }
        }
        let metrics = ui.theme_metrics();
        let border = metrics.field_border.max(0) * 2;
        let inner_h = (grid_height - border).max(0);
        let rows = ui[grid].rows();
        let vbar = rows as i32 * 24 > (inner_h - 24).max(0);
        let bar = if vbar {
            metrics.scrollbar_size.max(0)
        } else {
            0
        };
        let usable = (grid_width - border - bar).max(160);
        let total: i32 = widths.iter().sum();
        if total > 0 && total < usable {
            let spare = usable - total;
            let mut assigned = 0;
            for (index, width) in widths.iter_mut().enumerate() {
                let share = if index + 1 == count {
                    spare - assigned
                } else {
                    (i64::from(spare) * i64::from(*width) / i64::from(total)) as i32
                };
                *width += share;
                assigned += share;
            }
        }
        let user = user_widths.borrow();
        for (col, width) in widths.into_iter().enumerate() {
            if user.contains(&grid_column_key(path, &columns[col])) {
                continue;
            }
            if ui[grid].columns()[col].width() != width {
                ui[grid].set_column_width(col, width);
            }
        }
        return;
    }
    let GridColumnWidths {
        mins,
        desired,
        natural,
        flexible,
        free_text,
    } = grid_column_widths(ui, grid, columns);
    let mut widths = desired.clone();
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let inner_h = (grid_height - border).max(0);
    let rows = ui[grid].rows();
    let vbar = rows as i32 * 24 > (inner_h - 24).max(0);
    let bar = if vbar {
        metrics.scrollbar_size.max(0)
    } else {
        0
    };
    let usable = (grid_width - border - bar).max(120);
    let user = user_widths.borrow();
    let is_user = |col: usize| user.contains(&grid_column_key(path, &columns[col]));
    // User-set widths stay fixed; the other columns use the remaining space.
    let mut fixed_width = 0;
    let mut transformable: Vec<usize> = Vec::new();
    for col in 0..count {
        if is_user(col) {
            let current = ui[grid].columns()[col].width().max(mins[col]);
            widths[col] = current;
            fixed_width += current;
        } else {
            transformable.push(col);
        }
    }
    let usable_for_transform = (usable - fixed_width).max(80);
    let sum: i32 = transformable.iter().map(|&col| widths[col]).sum();
    if sum > usable_for_transform {
        let mut deficit = sum - usable_for_transform;
        // Columns already cut by the sensible cap shrink first so the other
        // columns keep their readable widths.
        let cut_flex: Vec<usize> = transformable
            .iter()
            .copied()
            .filter(|&col| flexible[col] && widths[col] > mins[col] && natural[col] > desired[col])
            .collect();
        let cap: i32 = cut_flex
            .iter()
            .map(|&col| widths[col] - mins[col])
            .sum::<i32>()
            .max(0);
        let take = deficit.min(cap);
        shrink_widths(&mut widths, &mins, &cut_flex, take);
        deficit -= take;
        if deficit > 0 {
            let flex: Vec<usize> = transformable
                .iter()
                .copied()
                .filter(|&col| {
                    flexible[col] && widths[col] > mins[col] && !(natural[col] > desired[col])
                })
                .collect();
            let cap: i32 = flex
                .iter()
                .map(|&col| widths[col] - mins[col])
                .sum::<i32>()
                .max(0);
            let take = deficit.min(cap);
            shrink_widths(&mut widths, &mins, &flex, take);
            deficit -= take;
        }
        if deficit > 0 {
            let rest: Vec<usize> = transformable
                .iter()
                .copied()
                .filter(|&col| widths[col] > mins[col])
                .collect();
            shrink_widths(&mut widths, &mins, &rest, deficit);
        }
    } else {
        let mut spare = usable_for_transform - sum;
        // Give spare width to columns whose text is cut, in proportion to how
        // much more each one needs.
        // Reference columns do not grow past their capped automatic width for
        // long duplicate-name details; the cut cell shows the full text in its
        // one-line tooltip instead.
        let ceiling = |col: usize| {
            if columns[col].reference {
                desired[col]
            } else {
                natural[col]
            }
        };
        let cut: Vec<usize> = transformable
            .iter()
            .copied()
            .filter(|&col| ceiling(col) > widths[col])
            .collect();
        if spare > 0 && !cut.is_empty() {
            let needs: Vec<i32> = cut.iter().map(|&col| ceiling(col) - widths[col]).collect();
            let need: i32 = needs.iter().copied().sum();
            let give = spare.min(need);
            grow_widths(&mut widths, &cut, &needs, give);
            spare -= give;
        }
        // Free text columns share the remaining spare width in proportion to
        // their content, with a sensible minimum.
        const FREE_TEXT_MIN_WIDTH: i32 = 120;
        let free_text_cols: Vec<usize> = transformable
            .iter()
            .copied()
            .filter(|&col| free_text[col])
            .collect();
        if spare > 0 && !free_text_cols.is_empty() {
            let short: Vec<usize> = free_text_cols
                .iter()
                .copied()
                .filter(|&col| widths[col] < FREE_TEXT_MIN_WIDTH)
                .collect();
            let needs: Vec<i32> = short
                .iter()
                .map(|&col| FREE_TEXT_MIN_WIDTH - widths[col])
                .collect();
            let min_need: i32 = needs.iter().copied().sum();
            let top_up = spare.min(min_need);
            grow_widths(&mut widths, &short, &needs, top_up);
            spare -= top_up;
            if spare > 0 {
                let weights: Vec<i32> = free_text_cols
                    .iter()
                    .map(|&col| natural[col].max(FREE_TEXT_MIN_WIDTH))
                    .collect();
                grow_widths(&mut widths, &free_text_cols, &weights, spare);
            }
        }
    }
    for (col, width) in widths.into_iter().enumerate() {
        if is_user(col) {
            continue;
        }
        if ui[grid].columns()[col].width() != width {
            ui[grid].set_column_width(col, width);
        }
    }
    // Truncated cells show their full text in a one-line tooltip.
    let rows = ui[grid].rows();
    let mut updates: Vec<(usize, usize, Option<String>)> = Vec::new();
    for (col, column) in columns.iter().enumerate() {
        let decoration = if column.reference { 8 + 20 + 17 } else { 8 };
        let width = ui[grid].columns()[col].width();
        for row in 0..rows {
            let text = ui[grid].cell(row, col);
            if text.is_empty() {
                continue;
            }
            let cut = ui.text_size(&text, false).width + decoration > width;
            let existing = ui[grid].cell_hint(row, col).map(str::to_owned);
            if cut {
                if existing.as_deref().is_none_or(str::is_empty) {
                    updates.push((row, col, Some(text)));
                }
            } else if existing.as_deref() == Some(text.as_str()) {
                updates.push((row, col, None));
            }
        }
    }
    for (row, col, hint) in updates {
        ui[grid].set_cell_hint(row, col, hint);
    }
}

/// Necessary width for a grid to show its columns without cutting sensible
/// names, used to split side-by-side list sections by need.
fn grid_needed_width(ui: &Ui<Msg>, grid: Handle<Grid<Msg>>, columns: &[GridColumnSpec]) -> i32 {
    let widths = grid_column_widths(ui, grid, columns);
    widths.desired.iter().sum::<i32>() + 2 * FIELD_X + 14
}

#[allow(clippy::too_many_arguments)]
fn layout_master_detail(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    page_index: usize,
    list_path: &FieldPath,
    content_width: i32,
    max_tab_height: i32,
) {
    let Some(md) = editor.master_details.get(list_path).cloned() else {
        return;
    };
    let Some(container) = editor.tab_layouts.get(page_index).map(|tab| tab.container) else {
        return;
    };
    let list_group = md.list_group;
    let list_grid = md.list_grid;
    let list_buttons = md.list_buttons.clone();
    let detail_group = md.detail_group;
    let detail_help = md.detail_help;
    let detail_cells = md.detail_cells.clone();
    let detail_lists = md.detail_lists.clone();
    let columns = editor
        .grids
        .get(list_path)
        .map(|grid| grid.columns.clone())
        .unwrap_or_default();

    let available_width = (content_width - 2 * TAB_MARGIN).max(200);
    let body_top = 4;
    let column_gap = 12;
    let distribute_grid = columns.iter().any(|column| {
        matches!(
            column.computed,
            Some(ComputedColumn::StatRequirementsSummary)
        )
    });
    let (detail_percent, detail_min) = if distribute_grid {
        (32, 220)
    } else {
        (36, 240)
    };
    let right_width = ((available_width - column_gap) * detail_percent / 100).max(detail_min);
    let left_width = (available_width - right_width - column_gap).max(280);
    let body_height = (max_tab_height - body_top - 8).max(100);
    let container_height = (body_top + body_height + 4 + TAB_BOTTOM).max(60);
    ui[container].set_bounds(0, 0, content_width, container_height);
    if let Some(tab) = editor.tab_layouts.get(page_index) {
        tab.content_height.set(container_height);
    }
    ui[list_group].set_bounds(TAB_MARGIN, body_top, left_width, body_height);
    ui[detail_group].set_bounds(
        TAB_MARGIN + left_width + column_gap,
        body_top,
        right_width,
        body_height,
    );

    let buttons_y = body_height - 8 - 23;
    let grid_height = (buttons_y - 22 - 6).max(80);
    let grid_width = (left_width - 2 * 8).max(80);
    ui[list_grid].set_bounds(8, 22, grid_width, grid_height);
    let list_user_widths = editor
        .grids
        .get(list_path)
        .map(|grid| grid.user_widths.clone())
        .unwrap_or_default();
    fit_record_grid_columns(
        ui,
        list_grid,
        grid_width,
        grid_height,
        list_path,
        &columns,
        &list_user_widths,
    );
    for (index, button) in list_buttons.iter().enumerate() {
        ui[*button].set_bounds(
            8 + index as i32 * (MD_LIST_BUTTON_WIDTH + MD_LIST_BUTTON_GAP),
            buttons_y,
            MD_LIST_BUTTON_WIDTH,
            21,
        );
    }

    let inner_width = (right_width - 2 * 8).max(80);
    let help_text = ui[detail_help].caption().to_owned();
    let help_height = wrapped_label_height(ui, &help_text, inner_width).max(14);
    ui[detail_help].set_bounds(8, 20, inner_width, help_height);
    let mut y = 20 + help_height + 4;

    let mut top_non_ref = Vec::new();
    let mut top_refs = Vec::new();
    let mut stats = Vec::new();
    for cell in &detail_cells {
        if cell
            .field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Stat(_)))
        {
            stats.push(cell.clone());
        } else if field_can_have_ref(&cell.field) {
            top_refs.push(cell.clone());
        } else {
            top_non_ref.push(cell.clone());
        }
    }
    let top_label_width = top_non_ref
        .iter()
        .chain(top_refs.iter())
        .map(|cell| ui.text_size(ui[cell.label].caption(), false).width + 2)
        .max()
        .unwrap_or(34)
        .max(34);
    let max_trailing = top_non_ref
        .iter()
        .map(|cell| cell_trailing_width(ui, editor, cell))
        .max()
        .unwrap_or(0);
    let min_top_required = top_label_width + FIELD_GAP + 64 + max_trailing;
    let top_cols = if inner_width >= min_top_required * 2 + COLUMN_GAP {
        2
    } else {
        1
    };
    let top_width = ((inner_width - COLUMN_GAP * (top_cols - 1)) / top_cols).max(60);
    for row_cells in top_non_ref.chunks(top_cols as usize) {
        let mut step = 26;
        for (col, cell) in row_cells.iter().enumerate() {
            let x = 8 + col as i32 * (top_width + COLUMN_GAP);
            let row_height = cell_row_height(ui, editor, cell);
            if row_height > ROW_HEIGHT {
                step = row_height;
            }
            layout_scalar_at_impl(
                ui,
                editor,
                cell,
                x,
                y,
                top_width,
                top_label_width,
                row_height,
                true,
                true,
            );
        }
        y += step;
    }
    for cell in &top_refs {
        let row_height = cell_row_height(ui, editor, cell);
        layout_scalar_at(
            ui,
            editor,
            cell,
            8,
            y,
            inner_width,
            top_label_width,
            row_height,
        );
        y += if row_height > ROW_HEIGHT {
            row_height
        } else {
            26
        };
    }
    if !stats.is_empty() {
        let stat_gap = 8;
        let stat_label_width = stats
            .iter()
            .map(|cell| ui.text_size(ui[cell.label].caption(), false).width + 2)
            .max()
            .unwrap_or(30)
            .max(28);
        let min_stat_width = (stat_label_width + 48).max(78);
        let stat_cols = if inner_width >= min_stat_width * 3 + stat_gap * 2 {
            3
        } else if inner_width >= min_stat_width * 2 + stat_gap {
            2
        } else {
            1
        };
        let stat_width = ((inner_width - stat_gap * (stat_cols - 1)) / stat_cols).max(70);
        for (index, cell) in stats.iter().enumerate() {
            let col = index as i32 % stat_cols;
            let row = index as i32 / stat_cols;
            let x = 8 + col * (stat_width + stat_gap);
            let cell_y = y + row * 26;
            layout_scalar_at_impl(
                ui,
                editor,
                cell,
                x,
                cell_y,
                stat_width,
                stat_label_width,
                26,
                true,
                false,
            );
        }
        let stat_rows = (stats.len() as i32 + stat_cols - 1) / stat_cols;
        y += stat_rows * 26 + 4;
    }
    let button_width = inner_width.clamp(120, 240);
    for list_ui in &detail_lists {
        let slots = list_ui.max_slots;
        let _ = slots;
        ui[list_ui.button].set_bounds(8, y + 4, button_width, 23);
        y += 23 + 4;
    }
}

/// Lays out a page made only of list sections (for example a shop's Trades and
/// Crafts tables): side by side on wide windows (split by the width each grid
/// needs), or as a tab strip showing one full-editor list on narrow windows.
fn layout_list_sections_page(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    tab: &TabLayout,
    content_width: i32,
    available: i32,
    max_tab_height: i32,
) -> i32 {
    let gap = COLUMN_GAP;
    let visible_height = max_tab_height.max(160);
    let needs: Vec<i32> = tab
        .sections
        .iter()
        .map(|section| match section.items.first() {
            Some(TabItem::List(cell)) => grid_needed_width(ui, cell.grid, &cell.columns),
            _ => 320,
        })
        .collect();
    let total_need: i32 = needs.iter().sum::<i32>().max(1);
    let side_by_side = tab.sections.len() == 2 && available >= total_need + gap;
    if side_by_side {
        if let Some(control) = tab.section_tabs {
            ui[control].set_visible(false);
        }
        for section in &tab.sections {
            ui[section.group].set_framed(true);
        }
        let usable = available - gap;
        let mut widths = Vec::with_capacity(tab.sections.len());
        let mut used = 0;
        for (index, need) in needs.iter().enumerate() {
            let width = if index + 1 == needs.len() {
                (usable - used).max(*need)
            } else {
                ((i64::from(usable) * i64::from(*need) / i64::from(total_need)) as i32).max(*need)
            };
            widths.push(width);
            used += width;
        }
        let mut x = TAB_MARGIN;
        let mut max_height = 60;
        for (section, width) in tab.sections.iter().zip(widths) {
            let height = layout_section_with(
                ui,
                editor,
                section,
                width,
                3,
                Some(visible_height),
                true,
                Some(80),
            );
            ui[section.group].set_bounds(x, 0, width, height.min(visible_height));
            ui[section.group].set_visible(!section.collapsed.get());
            place_collapsed_label(ui, section, x, 0, width, height.min(visible_height));
            max_height = max_height.max(height.min(visible_height));
            x += width + gap;
        }
        let height = (max_height + TAB_BOTTOM).max(60).min(visible_height);
        ui[tab.container].set_bounds(0, 0, content_width, height);
        return height;
    }
    // Narrow window: one tab per list section fills the whole editor.
    let show_tabs =
        tab.sections.len() > 1 && !tab.section_tab_indices.is_empty() && tab.section_tabs.is_some();
    let metrics = ui.theme_metrics();
    let inset = metrics.tab_page_inset.max(0);
    let (page_top, group_w) = if show_tabs {
        let control = tab.section_tabs.expect("section tabs");
        ui[control].set_visible(true);
        ui[control].set_bounds(TAB_MARGIN, 0, available, visible_height);
        (
            (metrics.tab_top + metrics.tab_height + inset + 1).max(0),
            (available - 2 * inset).max(1),
        )
    } else {
        (0, available)
    };
    let indices: Vec<usize> = if tab.section_tab_indices.is_empty() {
        (0..tab.sections.len()).collect()
    } else {
        tab.section_tab_indices.clone()
    };
    let active_tab = if show_tabs {
        tab.active_section_tab
            .get()
            .min(indices.len().saturating_sub(1))
    } else {
        0
    };
    let active_section = indices.get(active_tab).copied().unwrap_or(0);
    let group_x = if show_tabs {
        TAB_MARGIN + inset
    } else {
        TAB_MARGIN
    };
    let group_y = page_top;
    let group_h = (visible_height - group_y).max(80);
    let mut height = visible_height;
    for (index, section) in tab.sections.iter().enumerate() {
        let active = !show_tabs || index == active_section;
        if !active {
            ui[section.group].set_visible(false);
            ui[section.collapsed_label].set_visible(false);
            continue;
        }
        // A list section in the tab strip has no visible group caption, so lay
        // its contents out as a frameless container before measuring its top.
        ui[section.group].set_framed(false);
        let section_height = layout_section_with(
            ui,
            editor,
            section,
            group_w,
            3,
            Some(group_h),
            true,
            Some(80),
        );
        let section_height = section_height.min(group_h);
        ui[section.group].set_bounds(group_x, group_y, group_w, section_height);
        ui[section.group].set_visible(!section.collapsed.get());
        place_collapsed_label(ui, section, group_x, group_y, group_w, section_height);
        height = group_y + section_height;
    }
    let height = height.max(60).min(visible_height);
    ui[tab.container].set_bounds(0, 0, content_width, height);
    height
}

fn layout_tab(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    index: usize,
    content_width: i32,
    cols: i32,
    max_tab_height: i32,
) {
    let Some(tab) = editor.tab_layouts.get(index).cloned() else {
        return;
    };
    if let Some(list_path) = &tab.master_detail {
        layout_master_detail(ui, editor, index, list_path, content_width, max_tab_height);
        return;
    }
    if tab.stat_curve {
        if let Some(curve) = editor.stat_curve.as_ref() {
            let height = max_tab_height.max(120);
            ui[tab.container].set_bounds(0, 0, content_width, height);
            if let Some(layout) = editor.tab_layouts.get(index) {
                layout.content_height.set(height);
            }
            stat_curve::layout_curve_tab(ui, curve, 0, 0, content_width, height);
        }
        return;
    }
    let available = (content_width - 2 * TAB_MARGIN).max(1);
    let all_list_sections = tab.sections.len() > 1
        && tab.sections.iter().all(|section| {
            section.items.len() == 1 && matches!(section.items[0], TabItem::List(_))
        });
    if all_list_sections {
        let height =
            layout_list_sections_page(ui, editor, &tab, content_width, available, max_tab_height);
        if let Some(layout) = editor.tab_layouts.get(index) {
            layout.content_height.set(height);
        }
        return;
    }
    if let Some(height) = tab.fixed_height {
        let mut y = TAB_CONTENT_TOP;
        for section in &tab.sections {
            let mut section_height = 0;
            for item in &section.items {
                match item {
                    TabItem::Scalar(cell) => {
                        let row_height = cell_row_height(ui, editor, cell);
                        layout_scalar_at(
                            ui,
                            editor,
                            cell,
                            FIELD_X,
                            y,
                            available - 2 * FIELD_X,
                            LABEL_WIDTH,
                            row_height,
                        );
                        section_height = section_height.max(row_height);
                    }
                    TabItem::List(cell) => {
                        let bottom =
                            layout_list_cell(ui, cell, FIELD_X, y, available - 2 * FIELD_X, None);
                        section_height = section_height.max(bottom - y);
                    }
                }
            }
            ui[section.group].set_bounds(
                TAB_MARGIN,
                y,
                available,
                (section_height + SECTION_BOTTOM).max(24),
            );
            y += section_height + SECTION_BOTTOM + 8;
        }
        ui[tab.container].set_bounds(0, 0, content_width, height);
        if let Some(layout) = editor.tab_layouts.get(index) {
            layout.content_height.set(height);
        }
        return;
    }

    let section_min = tab
        .sections
        .iter()
        .map(|section| section_min_width(ui, editor, section))
        .fold(SECTION_COLUMN_MIN_WIDTH / 2, i32::max);
    let page_cols: usize = if tab.sections.len() <= 1 {
        1
    } else if available >= 2 * section_min + COLUMN_GAP {
        2
    } else {
        1
    };
    let col_width = if page_cols == 1 {
        available
    } else {
        ((available - COLUMN_GAP * (page_cols as i32 - 1)) / page_cols as i32).max(1)
    };
    let single_list_fill = tab.sections.len() == 1
        && tab.sections[0].items.len() == 1
        && matches!(tab.sections[0].items[0], TabItem::List(_));
    if single_list_fill {
        for section in &tab.sections {
            ui[section.group].set_framed(false);
        }
    }
    // References live in the Record header panel, so tab pages have no footer.
    let footer_height = 0;

    let mut measured: Vec<(usize, i32)> = Vec::new();
    for (section_index, section) in tab.sections.iter().enumerate() {
        let fill = if single_list_fill {
            Some((max_tab_height - footer_height - 4).max(60))
        } else {
            None
        };
        let height = layout_section(ui, editor, section, col_width, cols, fill);
        measured.push((section_index, height));
    }

    let sections_bottom;
    if single_list_fill {
        if let Some((section_index, height)) = measured.first().copied()
            && let Some(section) = tab.sections.get(section_index)
        {
            ui[section.group].set_bounds(TAB_MARGIN, 0, col_width, height);
            place_collapsed_label(ui, section, TAB_MARGIN, 0, col_width, height);
            sections_bottom = height;
        } else {
            sections_bottom = TAB_MARGIN;
        }
    } else {
        let mut col_y = vec![TAB_MARGIN; page_cols];
        for (section_index, height) in measured {
            let Some(section) = tab.sections.get(section_index) else {
                continue;
            };
            let col: usize = if page_cols == 1 {
                0
            } else {
                let mut best = 0;
                for candidate in 1..page_cols {
                    if col_y[candidate] < col_y[best] {
                        best = candidate;
                    }
                }
                best
            };
            let x = TAB_MARGIN + col as i32 * (col_width + COLUMN_GAP);
            let y = col_y[col];
            ui[section.group].set_bounds(x, y, col_width, height);
            place_collapsed_label(ui, section, x, y, col_width, height);
            col_y[col] = y + height + 8;
        }
        sections_bottom = col_y.iter().copied().max().unwrap_or(60).saturating_sub(8);
    }
    let footer_y = sections_bottom + if single_list_fill { 0 } else { 4 };
    let height = (footer_y + footer_height + if single_list_fill { 0 } else { TAB_BOTTOM }).max(60);
    ui[tab.container].set_bounds(0, 0, content_width, height);
    if let Some(layout) = editor.tab_layouts.get(index) {
        layout.content_height.set(height);
    }
}

fn place_collapsed_label(
    ui: &mut Ui<Msg>,
    section: &SectionLayout,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    if !section.collapsed.get() {
        return;
    }
    let inner = (width - 2 * FIELD_X).max(1);
    let label_height = (height - SECTION_BOTTOM).max(14);
    ui[section.collapsed_label].set_bounds(x + FIELD_X, y, inner, label_height);
}

pub(crate) fn layout_section(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    section: &SectionLayout,
    width: i32,
    max_scalar_cols: i32,
    fill_height: Option<i32>,
) -> i32 {
    layout_section_with(
        ui,
        editor,
        section,
        width,
        max_scalar_cols,
        fill_height,
        false,
        None,
    )
}

/// Minimum section width for the page-column decision. Sections containing a
/// coordinate pair need both axis fields side by side on one row (with the
/// shared label column), so narrow windows keep them in one full-width column.
fn section_min_width(ui: &Ui<Msg>, editor: &RecordEditor, section: &SectionLayout) -> i32 {
    let scalars: Vec<ScalarCell> = section
        .items
        .iter()
        .filter_map(|item| match item {
            TabItem::Scalar(cell) => Some(cell.clone()),
            TabItem::List(_) => None,
        })
        .collect();
    let has_pair = scalars.iter().any(|cell| {
        matches!(
            cell.coord_axis.as_ref().map(|axis| axis.kind),
            Some(CoordAxisKind::X | CoordAxisKind::Y)
        )
    });
    if !has_pair {
        return SECTION_COLUMN_MIN_WIDTH / 2;
    }
    let label_width = scalar_label_width(ui, &scalars, 0);
    let input_width = scalars
        .iter()
        .filter(|cell| cell.coord_axis.is_some())
        .map(|cell| cell_natural_input_width(editor, cell))
        .max()
        .unwrap_or(SPIN_MIN_WIDTH)
        .max(SPIN_MIN_WIDTH);
    let pair_width = 2 * (label_width + FIELD_GAP + input_width) + COLUMN_GAP + 2 * FIELD_X;
    pair_width.max(SECTION_COLUMN_MIN_WIDTH / 2)
}

fn is_coord_map_row(ui: &Ui<Msg>, cell: &ScalarCell) -> bool {
    cell.coord_axis
        .as_ref()
        .is_some_and(|axis| axis.kind == CoordAxisKind::Map)
        && cell.coord_pick.is_some_and(|pick| ui[pick].is_visible())
}

fn coord_pair_matches(left: &ScalarCell, right: &ScalarCell) -> bool {
    match (&left.coord_axis, &right.coord_axis) {
        (Some(x), Some(y)) => {
            x.kind == CoordAxisKind::X && y.kind == CoordAxisKind::Y && x.group == y.group
        }
        _ => false,
    }
}

fn scalar_row_metrics(ui: &Ui<Msg>, editor: &RecordEditor, cells: &[ScalarCell]) -> (i32, i32) {
    let mut height = ROW_HEIGHT;
    let mut bottom = 21;
    for cell in cells {
        let cell_height = cell_row_height(ui, editor, cell);
        if editor
            .gfx_fields
            .get(&cell.path)
            .is_some_and(|gfx| gfx.visible.get())
        {
            let gfx_bottom =
                GRAPHIC_BUTTON_HEIGHT + (GRAPHIC_ROW_HEIGHT - GRAPHIC_BUTTON_HEIGHT) / 2;
            height = height.max(cell_height.max(GRAPHIC_ROW_HEIGHT));
            bottom = bottom.max(gfx_bottom);
        } else {
            height = height.max(cell_height);
        }
    }
    (height, bottom)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScalarRowKind {
    Grid,
    Pair,
    Map,
}

#[allow(clippy::too_many_arguments)]
fn layout_section_with(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    section: &SectionLayout,
    width: i32,
    max_scalar_cols: i32,
    fill_height: Option<i32>,
    skip_group_help: bool,
    list_fill_floor: Option<i32>,
) -> i32 {
    let framed = ui[section.group].is_framed();
    let margin = if framed { FIELD_X } else { 2 };
    let inner_width = (width - 2 * margin).max(1);
    if section.collapsed.get() {
        ui[section.group].set_visible(false);
        let text = ui[section.collapsed_label].caption().to_owned();
        let height = wrapped_label_height(ui, &text, inner_width).max(14);
        ui[section.collapsed_label].set_visible(true);
        ui[section.collapsed_label].set_bounds(FIELD_X, 0, inner_width, height);
        return height + SECTION_BOTTOM;
    }
    ui[section.group].set_visible(true);
    ui[section.collapsed_label].set_visible(false);
    let top = if !framed {
        2
    } else if section.caption.is_empty() {
        TAB_CONTENT_TOP
    } else {
        SECTION_TOP
    };
    let mut scalars = Vec::new();
    let mut lists = Vec::new();
    for item in &section.items {
        match item {
            TabItem::Scalar(cell) => scalars.push(cell.clone()),
            TabItem::List(cell) => lists.push(cell.clone()),
        }
    }
    let mut y = top;
    let is_list_section = scalars.is_empty() && !lists.is_empty();
    if let Some(help) = section.group_help {
        let text = ui[help].caption().to_owned();
        if skip_group_help || is_list_section || text.trim().is_empty() {
            ui[help].set_visible(false);
        } else {
            let height = wrapped_label_height(ui, &text, inner_width).max(14);
            ui[help].set_bounds(FIELD_X, y, inner_width, height);
            ui[help].set_visible(true);
            y += height + 6;
        }
    }
    if !scalars.is_empty() {
        let label_width = scalar_label_width(ui, &scalars, 0);
        let required = scalars
            .iter()
            .map(|cell| {
                label_width
                    + FIELD_GAP
                    + cell_natural_input_width(editor, cell)
                    + cell_trailing_width(ui, editor, cell)
            })
            .max()
            .unwrap_or(0);
        let mut cols = max_scalar_cols.max(1);
        while cols > 1 {
            let candidate = ((inner_width - COLUMN_GAP * (cols - 1)) / cols).max(1);
            if candidate >= required {
                break;
            }
            cols -= 1;
        }
        // Pack rows by hand instead of a blind uniform grid: a coordinate map
        // gets its own full-width row (the picker and map link need room), and
        // an X/Y pair always shares one row even when the section is narrow.
        let grid_cell_w = ((inner_width - COLUMN_GAP * (cols - 1)) / cols).max(1);
        let pair_cell_w = ((inner_width - COLUMN_GAP) / 2).max(1);
        let mut plans: Vec<(ScalarRowKind, Vec<ScalarCell>)> = Vec::new();
        let mut pending: Vec<ScalarCell> = Vec::new();
        let mut index = 0;
        while index < scalars.len() {
            let cell = &scalars[index];
            if is_coord_map_row(ui, cell) {
                if !pending.is_empty() {
                    plans.push((ScalarRowKind::Grid, std::mem::take(&mut pending)));
                }
                plans.push((ScalarRowKind::Map, vec![cell.clone()]));
                index += 1;
            } else if index + 1 < scalars.len() && coord_pair_matches(cell, &scalars[index + 1]) {
                if !pending.is_empty() {
                    plans.push((ScalarRowKind::Grid, std::mem::take(&mut pending)));
                }
                plans.push((
                    ScalarRowKind::Pair,
                    vec![cell.clone(), scalars[index + 1].clone()],
                ));
                index += 2;
            } else {
                pending.push(cell.clone());
                index += 1;
                if pending.len() as i32 >= cols {
                    plans.push((ScalarRowKind::Grid, std::mem::take(&mut pending)));
                }
            }
        }
        if !pending.is_empty() {
            plans.push((ScalarRowKind::Grid, pending));
        }
        let metrics: Vec<(ScalarRowKind, Vec<ScalarCell>, i32, i32)> = plans
            .into_iter()
            .map(|(kind, cells)| {
                let (height, bottom) = scalar_row_metrics(ui, editor, &cells);
                (kind, cells, height, bottom)
            })
            .collect();
        let mut row_tops = Vec::with_capacity(metrics.len());
        let mut row_cursor = y;
        for (_, _, height, _) in &metrics {
            row_tops.push(row_cursor);
            row_cursor += height;
        }
        for (row, (kind, cells, height, _)) in metrics.iter().enumerate() {
            let cell_y = row_tops.get(row).copied().unwrap_or(y);
            for (col, cell) in cells.iter().enumerate() {
                let (x, cell_w) = match kind {
                    ScalarRowKind::Map => (margin, inner_width),
                    ScalarRowKind::Pair => (
                        margin + col as i32 * (pair_cell_w + COLUMN_GAP),
                        pair_cell_w,
                    ),
                    ScalarRowKind::Grid => (
                        margin + col as i32 * (grid_cell_w + COLUMN_GAP),
                        grid_cell_w,
                    ),
                };
                layout_scalar_at(ui, editor, cell, x, cell_y, cell_w, label_width, *height);
            }
        }
        y = match (row_tops.last(), metrics.last()) {
            (Some(top), Some((_, _, _, bottom))) => top + bottom,
            _ => y + 21,
        };
        if !lists.is_empty() {
            y += 6;
        }
    }
    for (list_index, cell) in lists.iter().enumerate() {
        let fill = if lists.len() == 1 && list_index == 0 {
            fill_height
        } else {
            None
        };
        y = layout_list_cell_filtered(ui, cell, margin, y, inner_width, fill, list_fill_floor);
        if list_index + 1 < lists.len() {
            y += 8;
        }
    }
    let bottom = if !framed {
        2
    } else if section.caption.is_empty() && fill_height.is_some() {
        TAB_BOTTOM
    } else {
        SECTION_BOTTOM
    };
    (y + bottom).max(24)
}

fn scalar_label_width(ui: &Ui<Msg>, cells: &[ScalarCell], minimum: i32) -> i32 {
    cells
        .iter()
        .map(|cell| measured_label_width(ui, cell))
        .max()
        .unwrap_or(0)
        .max(minimum)
}

#[allow(clippy::too_many_arguments)]
fn layout_scalar_at(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    cell: &ScalarCell,
    x: i32,
    y: i32,
    cell_width: i32,
    label_width: i32,
    row_height: i32,
) {
    layout_scalar_at_impl(
        ui,
        editor,
        cell,
        x,
        y,
        cell_width,
        label_width,
        row_height,
        true,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn layout_scalar_at_impl(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    cell: &ScalarCell,
    x: i32,
    y: i32,
    cell_width: i32,
    label_width: i32,
    row_height: i32,
    clamp_numeric: bool,
    allow_range: bool,
) {
    let mut trailing_width = cell_trailing_width(ui, editor, cell);
    if !allow_range
        && let Some(range) = cell.range
        && ui[range].is_visible()
    {
        trailing_width -= 4 + scalar_range_width(ui, cell);
    }
    let available = (cell_width - label_width - FIELD_GAP - trailing_width).max(0);
    let input_x = x + label_width + FIELD_GAP;
    let natural = cell_natural_input_width(editor, cell);
    let picker_width = graphic_button_width(editor, cell);
    let picker_height = graphic_button_height(editor, cell);
    let tall_row = row_height > ROW_HEIGHT;
    let label_dy = if tall_row { (row_height - 14) / 2 } else { 3 };
    let input_dy = if tall_row { (row_height - 21) / 2 } else { 0 };
    let check_dy = if tall_row { (row_height - 17) / 2 } else { 2 };
    let trailing_dy = if tall_row { (row_height - 14) / 2 } else { 3 };
    let picker_dy = if row_height > picker_height {
        (row_height - picker_height) / 2
    } else {
        0
    };

    ui[cell.label].set_bounds(x, y + label_dy, label_width, 14);

    let mut input_width = available.min(INPUT_MAX_WIDTH);
    match editor.fields.get(&cell.path) {
        Some(FieldBinding::IntSpin { .. }) | Some(FieldBinding::IntEdit { .. }) => {
            // Numeric boxes keep a fixed compact width sized by their range,
            // unless a compact detail cell must fit its available column.
            input_width = if clamp_numeric {
                natural.min(available.max(1))
            } else {
                natural
            };
        }
        Some(FieldBinding::Bool { .. }) | Some(FieldBinding::Checkbox { .. }) => {
            input_width = CHECKBOX_INPUT_WIDTH.min(available.max(1));
        }
        Some(FieldBinding::Str { .. }) => {
            input_width = available.min(STRING_INPUT_MAX_WIDTH);
        }
        Some(FieldBinding::Enum { .. })
        | Some(FieldBinding::Choice { .. })
        | Some(FieldBinding::Ref { .. }) => {
            input_width = available.min(CHOICE_INPUT_MAX_WIDTH);
        }
        _ => {}
    }
    match editor.fields.get_mut(&cell.path) {
        Some(FieldBinding::IntSpin { widget }) => {
            ui[*widget].set_bounds(input_x, y + input_dy, input_width, 21);
        }
        Some(FieldBinding::IntEdit { widget }) => {
            ui[*widget].set_bounds(input_x, y + input_dy, input_width, 21);
        }
        Some(FieldBinding::Str { widget }) => {
            ui[*widget].set_bounds(input_x, y + input_dy, input_width, 21);
        }
        Some(FieldBinding::Bool { widget }) | Some(FieldBinding::Checkbox { widget }) => {
            ui[*widget].set_bounds(input_x, y + check_dy, input_width, 17);
        }
        Some(FieldBinding::Enum { widget, .. }) | Some(FieldBinding::Choice { widget, .. }) => {
            ui[*widget].set_bounds(input_x, y + input_dy, input_width, 21);
        }
        Some(FieldBinding::Ref { field }) => {
            field.move_to(ui, input_x, y + input_dy, input_width);
        }
        None => {}
    }

    let mut trailing_x = input_x + input_width;
    if let Some(picker) = cell.picker {
        let visible = editor
            .gfx_fields
            .get(&cell.path)
            .is_some_and(|gfx| gfx.visible.get());
        ui[picker].set_bounds(trailing_x + 4, y + picker_dy, picker_width, picker_height);
        if visible {
            trailing_x += 4 + picker_width;
        }
    }
    if let Some(browse) = editor.gfx_browse_buttons.get(&cell.path).copied() {
        let visible = editor
            .gfx_fields
            .get(&cell.path)
            .is_some_and(|gfx| gfx.visible.get());
        let browse_dy = if row_height > 21 {
            (row_height - 21) / 2
        } else {
            0
        };
        ui[browse].set_bounds(trailing_x + 4, y + browse_dy, GRAPHIC_BROWSE_WIDTH, 21);
        if visible {
            trailing_x += 4 + GRAPHIC_BROWSE_WIDTH;
        }
    }
    let coord_visible = cell.coord_pick.is_some_and(|pick| ui[pick].is_visible());
    if coord_visible {
        trailing_x += 4;
        if let Some(pick) = cell.coord_pick {
            ui[pick].set_bounds(
                trailing_x,
                y + input_dy,
                coord_picker::COORD_BUTTON_WIDTH,
                21,
            );
        }
        trailing_x += coord_picker::COORD_BUTTON_WIDTH;
        if let Some(link) = cell.action_link
            && ui[link].is_visible()
        {
            trailing_x += 4;
            ui[link].set_bounds(trailing_x, y + trailing_dy, LINK_WIDTH, 15);
            trailing_x += LINK_WIDTH;
        }
    } else if let Some(link) = cell.action_link
        && ui[link].is_visible()
    {
        trailing_x += 4;
        ui[link].set_bounds(trailing_x, y + trailing_dy, LINK_WIDTH, 15);
        trailing_x += LINK_WIDTH;
    }
    if let Some(unit) = cell.unit {
        if ui[unit].is_visible() {
            trailing_x += 4;
            ui[unit].set_bounds(trailing_x, y + trailing_dy, UNIT_WIDTH, 14);
            trailing_x += UNIT_WIDTH;
        } else {
            ui[unit].set_bounds(trailing_x, y + trailing_dy, UNIT_WIDTH, 14);
        }
    }
    if cell.range.is_some() {
        // The range label is retained for tooltip/help data only and stays
        // hidden; the field row shows just the value and meaningful unit.
        if let Some(range) = cell.range {
            ui[range].set_visible(false);
        }
    }
    if ui[cell.error].is_visible() {
        trailing_x += 4;
        let width = ui.text_size(ui[cell.error].caption(), false).width + 2;
        ui[cell.error].set_bounds(trailing_x, y + trailing_dy, width, 14);
        trailing_x += width;
    }
    if let Some(hint) = cell.hint
        && ui[hint].is_visible()
    {
        trailing_x += 4;
        ui[hint].set_bounds(trailing_x, y + trailing_dy, HINT_WIDTH, 14);
    }
    let _ = (&cell.field, &cell.path);
}

fn buttons_height(count: usize) -> i32 {
    if count == 0 {
        0
    } else {
        (count as i32 - 1) * 24 + 21
    }
}

fn layout_buttons(ui: &mut Ui<Msg>, buttons: &[Handle<Button<Msg>>], x: i32, y: i32) {
    for (index, button) in buttons.iter().enumerate() {
        ui[*button].set_bounds(x, y + index as i32 * 24, BUTTON_WIDTH, 21);
    }
}

fn layout_buttons_horizontal(ui: &mut Ui<Msg>, buttons: &[Handle<Button<Msg>>], x: i32, y: i32) {
    for (index, button) in buttons.iter().enumerate() {
        ui[*button].set_bounds(
            x + index as i32 * (BUTTON_WIDTH + BUTTON_GAP),
            y,
            BUTTON_WIDTH,
            21,
        );
    }
}

fn nested_cell_height(ui: &Ui<Msg>, nested: &NestedCell, available: i32) -> i32 {
    let heading = ui[nested.label].caption();
    let mut height = wrapped_label_height(ui, heading, available).max(16) + 1;
    if let Some(explanation) = nested.explanation {
        let text = ui[explanation].caption();
        height += wrapped_label_height(ui, text, available) + 1;
    }
    let rows = ui[nested.grid].rows();
    let grid_height = (((rows as i32) + 1) * 24 + 4).clamp(56, NESTED_GRID_HEIGHT);
    let mut left = grid_height + 1;
    if nested.summary.is_some() {
        left += 15;
    }
    let right = if nested.buttons.is_empty() {
        0
    } else {
        buttons_height(nested.buttons.len())
    };
    height + left.max(right)
}

fn layout_list_cell(
    ui: &mut Ui<Msg>,
    cell: &ListCell,
    x: i32,
    y: i32,
    width: i32,
    max_height: Option<i32>,
) -> i32 {
    layout_list_cell_filtered(ui, cell, x, y, width, max_height, None)
}

fn layout_list_cell_filtered(
    ui: &mut Ui<Msg>,
    cell: &ListCell,
    x: i32,
    y: i32,
    width: i32,
    max_height: Option<i32>,
    list_fill_floor: Option<i32>,
) -> i32 {
    let _ = list_fill_floor;
    let mut cursor = y;
    if let Some(explanation) = cell.explanation {
        ui[explanation].set_visible(false);
    }
    let has_buttons = !cell.buttons.is_empty();
    let summary_height = if cell.summary.is_some() { 15 } else { 0 };
    let simulate_height = if cell.simulate.is_some() { 23 } else { 0 };
    let grid_width = width.max(1);
    let rows = ui[cell.grid].rows();
    let nested_total: i32 = cell
        .nested
        .iter()
        .map(|nested| nested_cell_height(ui, nested, width) + 6)
        .sum();
    let buttons_area = if has_buttons || cell.simulate.is_some() {
        23
    } else {
        0
    };
    let bottom_reserve = 8;
    let empty_needed = if rows == 0 {
        cell.empty_label
            .map(|label| {
                let caption = ui[label].caption().to_owned();
                wrapped_label_height(ui, &caption, (grid_width - 16).max(40)) + 24 + 8
            })
            .unwrap_or(56)
    } else {
        grid_height_for_rows(rows)
    };
    let grid_height = if let Some(max_height) = max_height {
        let reserve =
            summary_height + simulate_height + nested_total + buttons_area + bottom_reserve + 1;
        let available = max_height - cursor - reserve;
        available.max(1)
    } else {
        empty_needed
    };
    let grid_y = cursor;
    ui[cell.grid].set_bounds(x, grid_y, grid_width, grid_height);
    fit_record_grid_columns(
        ui,
        cell.grid,
        grid_width,
        grid_height,
        &cell.path,
        &cell.columns,
        &cell.user_widths,
    );
    if let Some(label) = cell.empty_label {
        let empty = rows == 0;
        ui[label].set_visible(empty);
        if empty {
            let caption = ui[label].caption().to_owned();
            let label_x = x + 8;
            let label_y = grid_y + 24 + 2;
            let label_w = (grid_width - 16).max(40);
            let max_label_h = (grid_y + grid_height - label_y - 3).max(14);
            let label_h = wrapped_label_height(ui, &caption, label_w)
                .max(14)
                .min(max_label_h);
            ui[label].set_bounds(label_x, label_y, label_w, label_h);
        }
    }
    // Buttons always sit in one horizontal row under the grid, at every size.
    let mut left_cursor = grid_y + grid_height + 1;
    if let Some(summary) = cell.summary {
        ui[summary].set_bounds(x, left_cursor, grid_width, 14);
        left_cursor += 15;
    }
    let mut buttons_y = left_cursor + 2;
    if has_buttons {
        layout_buttons_horizontal(ui, &cell.buttons, x, buttons_y);
    }
    if let Some(simulate) = cell.simulate {
        let simulate_x = x
            + cell.buttons.len() as i32 * (BUTTON_WIDTH + BUTTON_GAP)
            + if has_buttons { 4 } else { 0 };
        ui[simulate].set_bounds(simulate_x, buttons_y, SIMULATE_BUTTON_WIDTH, 21);
    }
    if has_buttons || cell.simulate.is_some() {
        buttons_y += 21;
    }
    cursor = if has_buttons || cell.simulate.is_some() {
        buttons_y
    } else {
        left_cursor
    };
    if !cell.nested.is_empty() {
        cursor += 6;
        for nested in &cell.nested {
            let heading = ui[nested.label].caption().to_owned();
            let heading_height = wrapped_label_height(ui, &heading, width).max(16);
            ui[nested.label].set_bounds(x, cursor, width, heading_height);
            cursor += heading_height + 1;
            if let Some(explanation) = nested.explanation {
                let text = ui[explanation].caption().to_owned();
                let height = wrapped_label_height(ui, &text, width);
                ui[explanation].set_bounds(x, cursor, width, height);
                cursor += height + 1;
            }
            let nested_buttons = !nested.buttons.is_empty();
            let nested_width = if nested_buttons {
                (width - BUTTON_COLUMN).max(1)
            } else {
                width
            };
            let rows = ui[nested.grid].rows();
            let nested_height = (((rows as i32) + 1) * 24 + 4).clamp(56, NESTED_GRID_HEIGHT);
            let nested_y = cursor;
            ui[nested.grid].set_bounds(x, nested_y, nested_width, nested_height);
            fit_record_grid_columns(
                ui,
                nested.grid,
                nested_width,
                nested_height,
                &nested.path,
                &nested.columns,
                &nested.user_widths,
            );
            if nested_buttons {
                layout_buttons(ui, &nested.buttons, x + nested_width + BUTTON_GAP, nested_y);
            }
            let mut left_cursor = nested_y + nested_height + 1;
            if let Some(summary) = nested.summary {
                ui[summary].set_bounds(x, left_cursor, nested_width, 14);
                left_cursor += 15;
            }
            let right_bottom = if nested_buttons {
                nested_y + buttons_height(nested.buttons.len())
            } else {
                nested_y
            };
            cursor = left_cursor.max(right_bottom);
            let _ = &nested.field_name;
        }
    }
    let _ = (&cell.path, &cell.field);
    cursor
}

fn truncate_to_width(ui: &Ui<Msg>, text: &str, width: i32) -> String {
    if ui.text_size(text, false).width <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('\u{2026}');
        if ui.text_size(&candidate, false).width > width {
            break;
        }
        out.push(ch);
    }
    out.push('\u{2026}');
    out
}

fn update_help(ui: &mut Ui<Msg>, editor: &RecordEditor) {
    let width = editor.width.get().max(200);
    let height = editor.help_height.get();
    let expanded = editor.help_expanded.get();
    let title = editor.help_title.borrow().clone();
    let body = editor.help_body.borrow().clone();
    let title_visible = !title.is_empty();
    let toggle = editor.help_toggle;
    ui[toggle].set_caption(if expanded { "-" } else { "+" });
    ui[toggle].set_bounds((width - 28).max(10), 2, 18, 16);

    if expanded {
        let content_width = (width - 10 - 28 - 6).max(40);
        let title_width = if title_visible {
            (ui.text_size(&title, true).width + 2).max(1)
        } else {
            0
        };
        let body_x = if title_visible {
            10 + title_width + 6
        } else {
            10
        };
        let body_width = (content_width - (body_x - 10)).max(20);
        let body_lines = if body.is_empty() {
            Vec::new()
        } else {
            let mut lines = wrap_lines(ui, &body, body_width, false);
            if lines.len() > 2 {
                lines.truncate(2);
                if let Some(last) = lines.last_mut() {
                    *last = truncate_to_width(ui, last, body_width);
                }
            }
            lines
        };
        ui[editor.help_title_label].set_caption(title);
        ui[editor.help_title_label].set_visible(title_visible);
        ui[editor.help_title_label].set_bounds(10, 2, title_width.max(1), 14);
        ui[editor.help_body_label].set_caption(body_lines.join("\n"));
        ui[editor.help_body_label].set_visible(!body_lines.is_empty());
        ui[editor.help_body_label].set_bounds(body_x, 2, body_width, (height - 4).max(1));
    } else {
        ui[editor.help_title_label].set_caption(title);
        ui[editor.help_title_label].set_visible(title_visible);
        ui[editor.help_title_label].set_bounds(10, 3, (width - 40).max(1), 14);
        ui[editor.help_body_label].set_caption("");
        ui[editor.help_body_label].set_visible(false);
    }

    ui[editor.help_background].set_bounds(0, 0, width, height);
    let scheme = ui.scheme().clone();
    ui[editor.help_background].set_color(Some(scheme.window));
    let background = editor.help_background;
    ui[background].draw(move |d| {
        d.line(Point::new(0, 0), Point::new(width, 0), scheme.button_shadow);
        d.line(
            Point::new(0, 1),
            Point::new(width, 1),
            scheme.button_highlight,
        );
    });
}

/// The value written when clearing a reference field: an integer id field
/// cleared by `[[fields.cases]]` resets to 0, plain references to `(none)`.
pub(crate) fn ref_clear_value(project: &Project, editor: &RecordEditor, path: &FieldPath) -> Value {
    let int_id = editor
        .fields
        .get(path)
        .is_some_and(|binding| match binding {
            FieldBinding::Ref { field } => field.uses_int_id(),
            _ => false,
        });
    // A polymorphic reference whose current discriminator maps to no table is
    // stored as a plain integer id, so clearing it must write 0 rather than a
    // reference value that would serialise as a string and not parse back.
    let no_target = !int_id
        && matches!(
            edit::reference_info(project, &editor.target, path),
            Ok(Some(info)) if info.table.is_none()
        );
    if int_id || no_target {
        Value::Int(0)
    } else {
        Value::Ref(RefValue::None)
    }
}

/// Resolves the record/map a reference field link points at, including a
/// case-driven table override or integer-id reference.
pub(crate) fn ref_open_target(
    project: &Project,
    editor: &RecordEditor,
    path: &FieldPath,
) -> Option<(String, Key)> {
    let Some(FieldBinding::Ref { field }) = editor.fields.get(path) else {
        return None;
    };
    let presentation = field.presentation();
    let value = edit::value_at_editor(project, &editor.target, path).ok()?;
    let table = presentation.table.clone();
    if presentation.int_id {
        let table = table?;
        let key = match value {
            Value::Int(number) if number > 0 => {
                let id = u32::try_from(number).ok()?;
                project.lock.table(&table)?.key_of(id)?.clone()
            }
            Value::Ref(RefValue::Key(key)) => key,
            _ => return None,
        };
        return Some((table, key));
    }
    if let Some(table) = table {
        return match value {
            Value::Ref(RefValue::Key(key)) => Some((table, key)),
            Value::Int(number) if number > 0 => {
                let id = u32::try_from(number).ok()?;
                let key = project.lock.table(&table)?.key_of(id)?.clone();
                Some((table, key))
            }
            Value::Ref(RefValue::Dangling(id)) => {
                let key = project.lock.table(&table)?.key_of(id)?.clone();
                Some((table, key))
            }
            _ => None,
        };
    }
    let info = edit::reference_info(project, &editor.target, path).ok()??;
    let table = info.table?;
    match info.value {
        Value::Ref(RefValue::Key(key)) => Some((table, key)),
        _ => None,
    }
}

/// Updates the description pane from the focused widget or the active tab.
pub fn refresh_help(ui: &mut Ui<Msg>, editor: &mut RecordEditor, _project: &Project) {
    let focused = ui.focused();
    refresh_help_for_focus(ui, editor, focused);
}

/// Updates the description pane for the widget with focus, mapping its id to a field.
pub fn refresh_help_for_focus(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    focused_id: Option<WidgetId>,
) {
    let mut focused: Option<(String, String)> = None;
    for (path, binding) in &editor.fields {
        if focused_id == Some(binding_id(binding))
            && editor
                .field_tabs
                .get(path)
                .is_none_or(|tab| *tab == editor.active_tab)
            && let Some(meta) = editor.field_meta.get(path)
        {
            focused = Some((meta.label.clone(), meta.help.clone()));
            break;
        }
    }
    if focused.is_none() {
        for grid in editor.grids.values() {
            if grid.tab_index == editor.active_tab && focused_id == Some(grid.grid.id()) {
                let list_cell = editor.tab_layouts.get(grid.tab_index).and_then(|tab| {
                    tab.sections.iter().find_map(|section| {
                        section.items.iter().find_map(|item| match item {
                            TabItem::List(cell) if cell.path == grid.path => Some((cell, section)),
                            _ => None,
                        })
                    })
                });
                let list_help = list_cell.map(|(cell, section)| {
                    let field_help_text = field_help(&cell.field);
                    let group_help_text = section
                        .group_help
                        .map(|help| ui[help].caption().to_owned())
                        .unwrap_or_default();
                    let body = if !field_help_text.trim().is_empty() {
                        field_help_text
                    } else {
                        group_help_text
                    };
                    (field_label(&cell.field), body)
                });
                let column = ui[grid.grid]
                    .selection()
                    .map(|((_, col), _)| col)
                    .or_else(|| ui[grid.grid].caret().map(|(_, col)| col));
                let column_help = column
                    .and_then(|column| grid.columns.get(column))
                    .and_then(|spec| {
                        let field = spec.field.as_ref()?;
                        let text = field_help_with_encoding(
                            &field_help(field),
                            field,
                            None,
                            spec.reference
                                || field.reference.is_some()
                                || field.element_reference.is_some(),
                        );
                        Some((field_label(field), text))
                    })
                    .filter(|(_, text)| !text.trim().is_empty());
                focused = column_help.or(list_help);
                break;
            }
        }
    }
    if focused.is_none()
        && let Some(arena) = editor.arena.as_deref()
    {
        focused = arena.help_for_focus(focused_id);
    }
    let active_tab = editor.tab_layouts.get(editor.active_tab);
    let list_tab = active_tab.is_some_and(|tab| {
        tab.sections.iter().any(|section| {
            section
                .items
                .iter()
                .any(|item| matches!(item, TabItem::List(_)))
        })
    });
    let pages_focused =
        focused_id.is_some_and(|id| editor.pages.is_some_and(|pages| pages.id() == id));
    let (title, body) = match focused {
        Some(help) => help,
        // Clicking an editor button keeps the current description so the
        // property pane does not resize under the pointer between press and
        // release; focusing the tab control still returns to the empty state.
        None if focused_id.is_some() && !pages_focused => (
            editor.help_title.borrow().clone(),
            editor.help_body.borrow().clone(),
        ),
        None if list_tab => (String::new(), String::new()),
        None => (
            String::new(),
            active_tab
                .map(|tab| tab.description.clone())
                .unwrap_or_default(),
        ),
    };
    *editor.help_title.borrow_mut() = title;
    *editor.help_body.borrow_mut() = body;
    if help_strip_height(editor) != editor.help_height.get() {
        layout_editor(ui, editor, editor.width.get());
    } else {
        update_help(ui, editor);
    }
}

/// Selects a tab by index, showing it immediately and updating the help pane.
pub fn select_tab(ui: &mut Ui<Msg>, editor: &mut RecordEditor, project: &Project, index: usize) {
    if index >= editor.tab_layouts.len() {
        return;
    }
    let switching = index != editor.active_tab;
    if switching {
        capture_focus_memory(ui, editor);
    }
    if !editor.tab_layouts[index].enabled.get() {
        if let Some(pages) = editor.pages
            && ui[pages].selected_index() != editor.active_tab
        {
            ui[pages].set_selected_index(editor.active_tab);
        }
        let sheets: Vec<(usize, Handle<TabSheet>)> = editor
            .tab_layouts
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| tab.sheet.map(|sheet| (i, sheet)))
            .collect();
        for (i, sheet) in sheets {
            ui[sheet].set_visible(i == editor.active_tab);
        }
        return;
    }
    editor.active_tab = index;
    editor.scroll = editor.tab_layouts[index].scroll;
    if let Some(pages) = editor.pages {
        if ui[pages].selected_index() != index {
            ui[pages].set_selected_index(index);
        }
        let sheets: Vec<Handle<TabSheet>> = editor
            .tab_layouts
            .iter()
            .filter_map(|tab| tab.sheet)
            .collect();
        for (i, sheet) in sheets.into_iter().enumerate() {
            ui[sheet].set_visible(i == index);
        }
    }
    layout_editor(ui, editor, editor.width.get());
    if switching && restore_tab_memory(ui, editor, project) {
        // Restored the remembered field or cell for the tab we returned to.
    } else if let Some(pages) = editor.pages {
        // Keep focus on the page control rather than in a field so the description
        // pane's empty state shows this tab's description until a field is focused.
        ui.focus(pages);
    }
    refresh_help(ui, editor, project);
}

/// Selects a tab by its caption, if it exists currently.
pub fn select_tab_by_caption(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    caption: &str,
) -> bool {
    let Some(index) = editor
        .tab_layouts
        .iter()
        .position(|tab| tab.caption == caption || tab.base_caption == caption)
    else {
        return false;
    };
    if !editor.tab_layouts[index].enabled.get() {
        return false;
    }
    select_tab(ui, editor, project, index);
    true
}

/// A list path without its row indexes (`crafts[0].ingredients` -> `crafts.ingredients`).
pub(crate) fn path_without_indexes(path: &FieldPath) -> String {
    let mut out = String::new();
    let mut chars = path.as_str().chars();
    while let Some(ch) = chars.next() {
        if ch == '[' {
            for next in chars.by_ref() {
                if next == ']' {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Stable key of a generated grid column: its list path without indexes plus
/// the schema field or computed column key, used per table in settings.
pub(crate) fn grid_column_key(path: &FieldPath, column: &GridColumnSpec) -> String {
    let column = if !column.row_path.is_empty() {
        let mut key = String::new();
        for (index, step) in column.row_path.iter().enumerate() {
            match step {
                RowPathStep::Field(name) => {
                    if index > 0 {
                        key.push('.');
                    }
                    key.push_str(name);
                }
                RowPathStep::Index(slot) => key.push_str(&format!("[{slot}]")),
            }
        }
        key
    } else if let Some(field) = &column.field {
        field.name.clone()
    } else {
        match &column.computed {
            Some(ComputedColumn::DropRatePercent { field }) => format!("{field}.percent"),
            Some(ComputedColumn::SimulatedDropPercent) => "simulated".to_owned(),
            Some(ComputedColumn::NestedListSummary { field, .. }) => field.clone(),
            Some(ComputedColumn::StatRequirementsSummary) => "stat_requirements".to_owned(),
            Some(ComputedColumn::RefListCount { field }) => format!("{field}.count"),
            None => column.label.clone(),
        }
    };
    format!("{}.{column}", path_without_indexes(path))
}

/// Applies saved user column widths to every grid in the editor, marking those
/// columns as touched so autosize leaves them alone.
pub(crate) fn apply_saved_grid_widths(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    widths: &BTreeMap<String, BTreeMap<String, i32>>,
) {
    for grid in editor.grids.values() {
        let Some(table_widths) = widths.get(&grid.schema_table) else {
            continue;
        };
        for (col, spec) in grid.columns.iter().enumerate() {
            let key = grid_column_key(&grid.path, spec);
            if let Some(&width) = table_widths.get(&key) {
                ui[grid.grid].set_column_width(col, width);
                grid.user_widths.borrow_mut().insert(key);
            }
        }
    }
}

fn column_width(ty: &FieldType, reference: bool) -> i32 {
    if reference {
        return 130;
    }
    match ty {
        FieldType::Int { .. } => 86,
        FieldType::String { .. } => 140,
        FieldType::Bool => 60,
        FieldType::Enum { .. } => 110,
        FieldType::List { .. } | FieldType::Struct(_) => 90,
    }
}

/// Formats one "Used by" source as readable text, never a raw path:
/// `<source record name> — <field label>`, with 1-based list positions.
/// Maps show their name and the entity site; quests fall back to the key.
pub(crate) fn format_source_site(project: &Project, site: &RefSite) -> String {
    let path = &site.path;
    match &site.source {
        Source::Record { table, key } => {
            let name = record_display_name(project, table, key);
            let what = format_field_path(project.schema(table), path);
            join_source_label(name, what)
        }
        Source::Attached {
            owner_table,
            owner_key,
            table,
            index: _,
        } => {
            let name = record_display_name(project, owner_table, owner_key);
            let what = format_field_path(project.schema(table), path);
            join_source_label(name, what)
        }
        Source::Map { key, site } => {
            let name = record_display_name(project, "maps", key);
            let map = project.map_documents.get(key);
            let schema = project.map_schema();
            let tile = map.zip(schema).and_then(|(map, schema)| {
                eostudio_core::map_model::entity_record_coord(map, schema, &site.layer, site.index)
            });
            let role = schema
                .and_then(|schema| schema.entity_layer(&site.layer))
                .and_then(|layer| layer.role.as_deref());
            let what = match role {
                Some("npc_spawn") => "NPC spawn",
                Some("warp") => "Warp",
                Some("item_spawn") => "Chest item",
                Some("sign") => "Sign",
                Some("door_key") => "Door",
                _ => "Entity",
            };
            let name = match tile {
                Some((x, y)) => format!("{name} ({x},{y})"),
                None => name,
            };
            join_source_label(name, what.to_owned())
        }
        Source::Quest { key } => {
            let name = crate::tooltips::quest_display_name(project, key);
            let raw = path.as_str();
            let state = eostudio_core::quest::quest_site_state(raw);
            match eostudio_core::quest::quest_site_call(raw) {
                Some(call) if !state.is_empty() => {
                    format!("Quest {name} ({call} in state {state})")
                }
                Some(call) => format!("Quest {name} ({call})"),
                None if state.is_empty() => format!("Quest {name}"),
                None => format!("Quest {name} (state {state})"),
            }
        }
    }
}

fn join_source_label(name: String, what: String) -> String {
    if what.is_empty() {
        name
    } else {
        format!("{name} \u{2013} {what}")
    }
}

/// Height a references panel needs for its current rows: the heading plus
/// the empty note or the link/heading rows, capped at five rows of links so
/// longer lists scroll inside the panel.
fn references_attach_extra(widget: &ReferencesWidget) -> i32 {
    if widget.attach_button.is_some() { 6 } else { 0 }
}

fn references_list_top(widget: &ReferencesWidget) -> i32 {
    REFERENCES_LIST_TOP + references_attach_extra(widget)
}

fn references_panel_height(widget: &ReferencesWidget) -> i32 {
    let top = references_list_top(widget);
    let content = if widget.links.is_empty() && widget.group_headings.is_empty() {
        top + REFERENCES_HEADING_HEIGHT + 2
    } else {
        let rows: i32 = widget
            .row_kinds
            .iter()
            .map(|row| match row {
                ReferenceListRow::Heading(_) => REFERENCES_GROUP_HEADING_HEIGHT,
                ReferenceListRow::Link(_) => REFERENCES_ROW_HEIGHT,
            })
            .sum();
        top + 2 + rows + 2
    };
    content.clamp(REFERENCES_MIN_PANEL_HEIGHT, REFERENCES_MAX_HEIGHT)
}

/// Adds the reusable "Referenced by (N)" panel to `parent`. It contains a
/// heading, a fixed-height scrollable list of icon + name links, and a dim
/// "Not referenced" label when there are no references. Call
/// [`layout_references_list`] whenever the parent reflows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_references_list(
    ui: &mut Ui<Msg>,
    parent: impl Into<Parent> + Copy,
    doc_key: &DocKey,
    project: &Project,
    refs: &RefIndex,
    table: &str,
    key: &Key,
    thumbs: Option<&ThumbService>,
) -> ReferencesWidget {
    let specs = associations::reference_groups(project, refs, table, key);
    let multiple_groups = specs.len() > 1;
    let count: usize = specs.iter().map(|group| group.rows.len()).sum();
    let panel = ui.add(
        parent,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, 240, REFERENCES_MIN_PANEL_HEIGHT),
    );
    let heading = ui.add(
        panel,
        Label::new(format!("Referenced by ({count})"))
            .show_accel_char(false)
            .bounds(0, 0, 240, REFERENCES_HEADING_HEIGHT),
    );
    let attach_spec = associations::attach_specs(project, table)
        .into_iter()
        .next();
    let attach_button = attach_spec.map(|spec| {
        let attach_noun =
            crate::display::table_singular_title_in(Some(project), &spec.source_table);
        let caption = format!("Attach to {attach_noun}\u{2026}");
        ui.add(
            panel,
            Button::new(caption)
                .with_hint(format!("Choose the {attach_noun} that opens this record"))
                .bounds(240 - 4 - 116, 0, 116, REFERENCES_ATTACH_HEIGHT)
                .on_click(Msg::Editor(EditorMsg::AttachSource {
                    doc: doc_key.clone(),
                })),
        )
    });
    let list_top = REFERENCES_LIST_TOP + if attach_button.is_some() { 6 } else { 0 };
    let scroll = ui.add(
        panel,
        ScrollBox::new()
            .visible(count > 0)
            .bounds(0, list_top, 240, REFERENCES_ROW_HEIGHT),
    );
    let empty = ui.add(
        panel,
        Label::new("Not referenced")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(4, list_top + 2, 232, 14)
            .visible(count == 0),
    );
    let mut links = Vec::with_capacity(count);
    let mut captions = Vec::with_capacity(count);
    let mut icon_keys = Vec::new();
    let mut group_headings = Vec::with_capacity(specs.len());
    let mut group_captions = Vec::with_capacity(specs.len());
    let mut row_kinds = Vec::new();
    for spec in specs {
        let group_caption = format!("{} ({})", spec.caption, spec.rows.len());
        if multiple_groups {
            let group_heading = ui.add(
                scroll,
                Label::new(group_caption.clone())
                    .bold(true)
                    .show_accel_char(false)
                    .bounds(4, 2, 232, 14),
            );
            row_kinds.push(ReferenceListRow::Heading(group_headings.len()));
            group_headings.push(group_heading);
        }
        group_captions.push(group_caption);
        for row in spec.rows {
            let (image, icon_key) = associations::reference_row_icon(project, &row, thumbs);
            let link = ui.add(
                scroll,
                LinkLabel::new(row.caption.clone())
                    .image(image)
                    .with_hint(row.caption.clone())
                    .bounds(4, 4, 10, 15)
                    .on_click(Msg::Editor(EditorMsg::OpenSource {
                        source: row.source,
                        state: row.state,
                    })),
            );
            row_kinds.push(ReferenceListRow::Link(links.len()));
            links.push(link);
            captions.push(row.caption);
            if let Some(key) = icon_key {
                icon_keys.push((link, key));
            }
        }
    }
    ReferencesWidget {
        panel,
        heading,
        scroll,
        empty,
        links,
        captions,
        icon_keys,
        group_headings,
        group_captions,
        row_kinds,
        attach_button,
        layout_bounds: Cell::new(None),
    }
}

/// Rebuilds one editor's grouped Referenced-by list from the current project
/// and reference index (live references, M5 F).
pub fn refresh_references(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    refs: &RefIndex,
    thumbs: Option<&ThumbService>,
) {
    let table = editor.target.table.clone();
    let key = editor.target.key.clone();
    let old_widget = &editor.references;
    for heading in &old_widget.group_headings {
        ui.remove(*heading);
    }
    for link in &old_widget.links {
        ui.remove(*link);
    }
    let widget = &mut editor.references;
    widget.links.clear();
    widget.captions.clear();
    widget.icon_keys.clear();
    widget.group_headings.clear();
    widget.group_captions.clear();
    widget.row_kinds.clear();
    let specs = associations::reference_groups(project, refs, &table, &key);
    let multiple_groups = specs.len() > 1;
    let count: usize = specs.iter().map(|group| group.rows.len()).sum();
    ui[widget.heading].set_caption(format!("Referenced by ({count})"));
    ui[widget.scroll].set_visible(count > 0);
    ui[widget.empty].set_visible(count == 0);
    for spec in specs {
        let group_caption = format!("{} ({})", spec.caption, spec.rows.len());
        if multiple_groups {
            let group_heading = ui.add(
                widget.scroll,
                Label::new(group_caption.clone())
                    .bold(true)
                    .show_accel_char(false)
                    .bounds(4, 2, 232, 14),
            );
            widget
                .row_kinds
                .push(ReferenceListRow::Heading(widget.group_headings.len()));
            widget.group_headings.push(group_heading);
        }
        widget.group_captions.push(group_caption);
        for row in spec.rows {
            let (image, icon_key) = associations::reference_row_icon(project, &row, thumbs);
            let link = ui.add(
                widget.scroll,
                LinkLabel::new(row.caption.clone())
                    .image(image)
                    .with_hint(row.caption.clone())
                    .bounds(4, 4, 10, 15)
                    .on_click(Msg::Editor(EditorMsg::OpenSource {
                        source: row.source,
                        state: row.state,
                    })),
            );
            widget
                .row_kinds
                .push(ReferenceListRow::Link(widget.links.len()));
            widget.links.push(link);
            widget.captions.push(row.caption);
            if let Some(key) = icon_key {
                widget.icon_keys.push((link, key));
            }
        }
    }
    // Re-layout just the references panel in place, using the last known
    // relative bounds so background documents work too (their live widget
    // rects are absent while their dock tab is hidden). Re-running the whole
    // editor layout for a background document would use its hidden tab pages'
    // stale height budget and shrink the active tab's grids.
    let bounds = editor.references.layout_bounds.get().or_else(|| {
        let panel_handle = editor.references.panel;
        let group_handle = editor.header_layout.group;
        let panel_rect = ui.widget_rect(panel_handle)?;
        let group_rect = ui.widget_rect(group_handle)?;
        Some((
            panel_rect.x - group_rect.x,
            panel_rect.y - group_rect.y,
            panel_rect.width,
            panel_rect.height,
        ))
    });
    if let Some((x, y, width, height)) = bounds {
        layout_references_list(ui, &editor.references, x, y, width, height);
    }
}

/// Positions a references panel inside `(x, y, width, height)` and sizes its
/// list from the available height (four to five 20 px rows, scrolling beyond).
pub(crate) fn layout_references_list(
    ui: &mut Ui<Msg>,
    widget: &ReferencesWidget,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    let width = width.max(80);
    let height = height.max(REFERENCES_MIN_PANEL_HEIGHT);
    widget.layout_bounds.set(Some((x, y, width, height)));
    ui[widget.panel].set_bounds(x, y, width, height);
    let attach_width = match widget.attach_button {
        Some(button) => {
            let caption = ui[button].caption().to_owned();
            let needed = ui.text_size(&caption, false).width + 10;
            needed.clamp(20, (width - 8).max(20)).min(116)
        }
        None => 0,
    };
    let heading_width = if attach_width > 0 {
        (width - attach_width - 10).max(0)
    } else {
        width
    };
    let heading_full = format!("Referenced by ({})", widget.links.len());
    let heading_shown = if ui.text_size(&heading_full, false).width <= heading_width {
        heading_full
    } else if heading_width >= 8 {
        truncate_to_width(ui, &heading_full, heading_width)
    } else {
        String::new()
    };
    if ui[widget.heading].caption() != heading_shown {
        ui[widget.heading].set_caption(heading_shown);
    }
    let heading_visible = !ui[widget.heading].caption().is_empty();
    ui[widget.heading].set_visible(heading_visible);
    ui[widget.heading].set_bounds(0, 0, heading_width.max(1), REFERENCES_HEADING_HEIGHT);
    if let Some(button) = widget.attach_button {
        ui[button].set_bounds(
            width - 4 - attach_width,
            0,
            attach_width,
            REFERENCES_ATTACH_HEIGHT,
        );
    }
    let list_top = references_list_top(widget);
    let list_height = (height - list_top).max(0);
    ui[widget.scroll].set_bounds(0, list_top, width, list_height);
    ui[widget.empty].set_bounds(4, list_top + 2, (width - 8).max(20), 14);
    // Leave room for the icon, its gap, link padding and the vertical scroll
    // bar so long captions are ellipsised instead of causing horizontal scroll.
    let max_caption_width = (width - 48).max(20);
    let mut cursor_y = 2;
    for row_kind in &widget.row_kinds {
        match *row_kind {
            ReferenceListRow::Heading(index) => {
                if let Some(heading) = widget.group_headings.get(index) {
                    ui[*heading].set_bounds(4, cursor_y, (width - 8).max(20), 14);
                }
                cursor_y += REFERENCES_GROUP_HEADING_HEIGHT;
            }
            ReferenceListRow::Link(index) => {
                if let Some(link) = widget.links.get(index) {
                    let caption = widget
                        .captions
                        .get(index)
                        .map(|full| truncate_to_width(ui, full, max_caption_width))
                        .unwrap_or_default();
                    if ui[*link].caption() != caption {
                        ui[*link].set_caption(caption);
                    }
                    ui[*link].set_bounds(4, cursor_y, 10, 15);
                }
                cursor_y += REFERENCES_ROW_HEIGHT;
            }
        }
    }
}

/// Applies an arrived record-icon thumbnail to record-reference links.
pub fn apply_references_thumb_ready(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    key: &ThumbKey,
    image: &Image,
) {
    for (link, icon_key) in &editor.references.icon_keys {
        if icon_key == key {
            ui[*link].set_image(Some(image.clone()));
        }
    }
}

/// Renders a field path with schema labels and no raw list indices:
/// `trades[4].item_id` becomes `Trade`, `crafts[0].ingredients[2].item_id`
/// becomes `Craft Ingredient`.
fn format_field_path(schema: Option<&Schema>, path: &FieldPath) -> String {
    let tokens = tokenize_path(path.as_str());
    let mut parts: Vec<String> = Vec::new();
    let mut current_fields: Option<&[Field]> = schema.map(|schema| schema.fields.as_slice());
    let mut current_type: Option<&FieldType> = None;
    let mut after_index = false;
    for (token_index, token) in tokens.iter().enumerate() {
        match token {
            PathToken::Field(name) => {
                let last = token_index + 1 == tokens.len();
                let field =
                    current_fields.and_then(|fields| fields.iter().find(|f| f.name == *name));
                if after_index && last && field.is_some_and(|field| field.reference.is_some()) {
                    // The leaf is the referenced value inside a list row; the
                    // singular list label already names the row (`Trade`, not
                    // `Trades #5 Item`).
                    break;
                }
                let label = match field {
                    Some(field) => {
                        current_type = Some(&field.ty);
                        current_fields = match &field.ty {
                            FieldType::Struct(fields) => Some(fields.as_slice()),
                            _ => None,
                        };
                        field_label(field)
                    }
                    None => {
                        current_type = None;
                        current_fields = None;
                        humanize_name(name)
                    }
                };
                parts.push(label);
                after_index = false;
            }
            PathToken::Index => {
                if let Some(last) = parts.last_mut() {
                    *last = singularize_label(last);
                }
                let item = match current_type {
                    Some(FieldType::List { item, .. }) => Some(item.as_ref()),
                    _ => None,
                };
                current_type = item;
                current_fields = match item {
                    Some(FieldType::Struct(fields)) => Some(fields.as_slice()),
                    _ => None,
                };
                after_index = true;
            }
        }
    }
    parts.join(" ")
}

fn singularize_label(label: &str) -> String {
    if label.eq_ignore_ascii_case("classes") {
        return label
            .char_indices()
            .take(label.chars().count().saturating_sub(2))
            .map(|(_, ch)| ch)
            .collect();
    }
    if let Some(stem) = label.strip_suffix("ies") {
        return format!("{stem}y");
    }
    if label.ends_with('s') && !label.ends_with("ss") {
        return label[..label.len() - 1].to_owned();
    }
    label.to_owned()
}

enum PathToken {
    Field(String),
    Index,
}

fn tokenize_path(path: &str) -> Vec<PathToken> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = path.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        match chars[index] {
            '.' => index += 1,
            '[' => {
                index += 1;
                while index < chars.len() && chars[index] != ']' {
                    index += 1;
                }
                tokens.push(PathToken::Index);
                if index < chars.len() {
                    index += 1;
                }
            }
            _ => {
                let start = index;
                while index < chars.len() && chars[index] != '.' && chars[index] != '[' {
                    index += 1;
                }
                let name: String = chars[start..index].iter().collect();
                if !name.is_empty() {
                    tokens.push(PathToken::Field(name));
                }
            }
        }
    }
    tokens
}

fn set_ref_field_hidden(ui: &mut Ui<Msg>, field: &RefField) {
    ui[field.frame].set_visible(false);
    ui[field.focus].set_visible(false);
    ui[field.link].set_visible(false);
    ui[field.none].set_visible(false);
    ui[field.id].set_visible(false);
    ui[field.drop].set_visible(false);
    ui[field.broken].set_visible(false);
    ui[field.pick_fix].set_visible(false);
    ui[field.clear_fix].set_visible(false);
}

fn hide_scalar_variants(ui: &mut Ui<Msg>, variants: &ScalarVariants) {
    if let Some(widget) = variants.int_spin {
        ui[widget].set_visible(false);
    }
    if let Some(widget) = variants.int_edit {
        ui[widget].set_visible(false);
    }
    if let Some(widget) = variants.str_edit {
        ui[widget].set_visible(false);
    }
    if let Some(widget) = variants.bool_check {
        ui[widget].set_visible(false);
    }
    if let Some(widget) = variants.checkbox {
        ui[widget].set_visible(false);
    }
    if let Some(widget) = variants.enum_combo {
        ui[widget].set_visible(false);
    }
    if let Some(widget) = variants.choice {
        ui[widget].set_visible(false);
    }
    if let Some(field) = &variants.reference {
        set_ref_field_hidden(ui, field);
    }
}

fn set_scalar_variants_hint(ui: &mut Ui<Msg>, variants: &ScalarVariants, hint: &str, help: &str) {
    if let Some(widget) = variants.int_spin {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
    if let Some(widget) = variants.int_edit {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
    if let Some(widget) = variants.str_edit {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
    if let Some(widget) = variants.bool_check {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
    if let Some(widget) = variants.checkbox {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
    if let Some(widget) = variants.enum_combo {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
    if let Some(widget) = variants.choice {
        if ui[widget].hint() != hint {
            ui[widget].set_hint(hint.to_owned());
        }
        if ui[widget].accessible_description() != Some(help) {
            ui[widget].set_accessible_description(help.to_owned());
        }
    }
}

fn show_binding(ui: &mut Ui<Msg>, binding: &FieldBinding) {
    match binding {
        FieldBinding::IntSpin { widget } => ui[*widget].set_visible(true),
        FieldBinding::IntEdit { widget } => ui[*widget].set_visible(true),
        FieldBinding::Str { widget } => ui[*widget].set_visible(true),
        FieldBinding::Bool { widget } => ui[*widget].set_visible(true),
        FieldBinding::Checkbox { widget } => ui[*widget].set_visible(true),
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => {
            ui[*widget].set_visible(true)
        }
        FieldBinding::Ref { field } => {
            // refresh_ref_field picks the visible sub-controls for the current display.
            ui[field.focus].set_visible(true);
        }
    }
}

fn enable_binding(ui: &mut Ui<Msg>, binding: &FieldBinding, enabled: bool) {
    match binding {
        FieldBinding::IntSpin { widget } => ui[*widget].set_enabled(enabled),
        FieldBinding::IntEdit { widget } => ui[*widget].set_enabled(enabled),
        FieldBinding::Str { widget } => ui[*widget].set_enabled(enabled),
        FieldBinding::Bool { widget } => ui[*widget].set_enabled(enabled),
        FieldBinding::Checkbox { widget } => ui[*widget].set_enabled(enabled),
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => {
            ui[*widget].set_enabled(enabled)
        }
        FieldBinding::Ref { field } => field.set_field_enabled(enabled),
    }
}

/// The paperdoll library pair used for an item field's inline doll thumbnail:
/// the item's own gender when the type has a `gender_field`, otherwise male.
pub(crate) fn item_doll_thumbnail_file(record: &Record, project: &Project) -> Option<String> {
    let kind = project.item_paperdoll(record)?;
    let male = if project.item_gender_field(record).is_some() {
        project.item_gender(record).unwrap_or(false)
    } else {
        true
    };
    eostudio_core::gfx_lib::paperdoll_file(kind, male).map(str::to_owned)
}

fn records_noun(project: &Project, table: &str) -> String {
    match table {
        "npcs" => "NPCs".to_owned(),
        "items" => "items".to_owned(),
        "spells" => "spells".to_owned(),
        "classes" => "classes".to_owned(),
        "shops" => "shops".to_owned(),
        "inns" => "inns".to_owned(),
        "skill_masters" => "skill masters".to_owned(),
        _ => format!(
            "{}s",
            crate::display::table_singular_noun_in(Some(project), table)
        ),
    }
}

fn condition_value_label(record: &Record, field: &str) -> String {
    match record.get(field) {
        Some(Value::Enum(variant)) => variant.clone(),
        Some(Value::Int(number)) => number.to_string(),
        Some(Value::Str(text)) => text.clone(),
        _ => "this type".to_owned(),
    }
}

fn not_used_text(
    project: &Project,
    record: &Record,
    condition_field: Option<&str>,
    owner_table: &str,
) -> String {
    let type_label = condition_field
        .map(|field| condition_value_label(record, field))
        .unwrap_or_else(|| "these".to_owned());
    format!(
        "Not used by {type_label} {}",
        records_noun(project, owner_table)
    )
}

fn refresh_dynamic_presentation(ui: &mut Ui<Msg>, editor: &mut RecordEditor, project: &Project) {
    let record = project
        .tables
        .get(&editor.target.table)
        .and_then(|records| records.get(&editor.target.key))
        .cloned()
        .unwrap_or_default();
    // Case switches can add or remove coordinate roles (for example an item
    // changing between Teleport and Armor), so keep the flow-layout pair hint
    // in step with the active roles.
    for cell in &mut editor.header_layout.cells {
        cell.coord_axis = coord_picker::axis_for_field(&cell.field, &record);
    }
    for tab in &mut editor.tab_layouts {
        for section in &mut tab.sections {
            for item in &mut section.items {
                if let TabItem::Scalar(cell) = item {
                    cell.coord_axis = coord_picker::axis_for_field(&cell.field, &record);
                }
            }
        }
    }

    let schema_fields = project
        .schema(&editor.target.table)
        .map(|schema| schema.fields.clone())
        .unwrap_or_default();
    let mut cells: Vec<ScalarCell> = editor.header_layout.cells.clone();
    for tab in &editor.tab_layouts {
        for section in &tab.sections {
            for item in &section.items {
                if let TabItem::Scalar(cell) = item {
                    cells.push(cell.clone());
                }
            }
        }
    }
    for cell in &cells {
        let field = &cell.field;
        let applies = field.applies_to(&record);
        let presentation = field.presentation_for(&record);
        let raw_help = presentation_help(field, &presentation);
        let range_bounds = coord_picker::coord_axis_bounds(project, &schema_fields, &record, field)
            .or_else(|| presentation.int_bounds());
        let is_reference = presentation.reference.is_some()
            || field.reference.is_some()
            || field.element_reference.is_some();
        let help = field_help_with_encoding(&raw_help, field, range_bounds, is_reference);
        let tooltip = field_tooltip_text(&raw_help, field, range_bounds, is_reference);
        let label = presentation_label(field, &presentation);

        let (ref_table, ref_int_id) = match &presentation.reference {
            Some(FieldRef::Table(table)) => (Some(table.clone()), field.reference.is_none()),
            Some(FieldRef::Polymorphic { .. }) | None => (None, false),
        };
        let ref_quest_behavior =
            eostudio_core::quest::is_quest_behavior(&presentation.roles, ref_table.as_deref());
        if let Some(reference) = &cell.variants.reference {
            reference.set_field_enabled(applies);
            reference.set_presentation(ref_table, ref_int_id, ref_quest_behavior);
            reference.set_help(ui, tooltip.clone());
        }
        hide_scalar_variants(ui, &cell.variants);
        let active = binding_for_presentation(
            &cell.variants,
            field,
            &presentation,
            &cell.schema_table,
            project,
            &editor.target,
            &cell.path,
        );
        let active_is_numeric = matches!(
            &active,
            Some(FieldBinding::IntSpin { .. }) | Some(FieldBinding::IntEdit { .. })
        );
        let gfx_role = presentation.roles.iter().find_map(|role| match role {
            Role::Graphic(Some(file)) => Some((file.clone(), false)),
            Role::DollGraphic => Some((String::new(), true)),
            _ => None,
        });
        let gfx_is_doll = gfx_role.as_ref().is_some_and(|(_, doll)| *doll);
        let has_paperdoll =
            editor.target.table == "items" && project.item_paperdoll(&record).is_some();
        let gfx_visible = cell.picker.is_some()
            && active_is_numeric
            && gfx_role.is_some()
            && (!gfx_is_doll || has_paperdoll);

        let value = edit::value_at_editor(project, &editor.target, &cell.path).ok();
        let warning = out_of_range_warning(field, value.as_ref(), range_bounds);
        set_scalar_variants_hint(
            ui,
            &cell.variants,
            warning.as_deref().unwrap_or(&tooltip),
            &help,
        );
        if let Some(range) = cell.range
            && let Some(text) = field_range_label(field, range_bounds)
        {
            ui[range].set_caption(text);
            ui[range].set_hint(field_range_hint(field, range_bounds));
        }
        mark_scalar_range_warning(ui, cell, warning.as_deref());
        ui[cell.label].set_caption(format!("{label}:"));
        ui[cell.label].set_hint(tooltip.clone());
        ui[cell.label].set_accessible_description(help.clone());
        ui[cell.label].set_enabled(applies);

        if let Some(unit) = cell.unit {
            let text = presentation_unit(field, &presentation).unwrap_or_default();
            let show = !unit_redundant(&label, &text);
            ui[unit].set_caption(text);
            ui[unit].set_visible(show);
            ui[unit].set_enabled(applies);
        }
        if let Some(range) = cell.range {
            // Range info lives in tooltips and the help strip; the old inline
            // dim label stays out of the field row.
            let visible = if matches!(field.ty, FieldType::String { .. }) {
                true
            } else {
                active_is_numeric && !gfx_visible
            };
            ui[range].set_visible(false);
            ui[range].set_enabled(applies);
            editor.range_visible.insert(cell.path.clone(), visible);
        }
        if let Some(picker) = cell.picker {
            ui[picker].set_visible(gfx_visible);
            ui[picker].set_enabled(applies);
        }
        if let Some(browse) = editor.gfx_browse_buttons.get(&cell.path).copied() {
            ui[browse].set_visible(gfx_visible);
            ui[browse].set_enabled(applies);
        }
        if let Some(gfx) = editor.gfx_fields.get_mut(&cell.path) {
            if let Some((file, doll)) = &gfx_role {
                if gfx.gfx_file != *file {
                    gfx.gfx_file = file.clone();
                }
                if gfx.doll != *doll {
                    gfx.doll = *doll;
                }
            }
            gfx.visible.set(gfx_visible);
        }
        if let Some(coord) = &cell.coord {
            let coord_active = applies && coord.is_active(field, &record);
            if let Some(pick) = cell.coord_pick {
                ui[pick].set_visible(coord_active);
                ui[pick].set_enabled(coord_active);
            }
            if let Some(link) = cell.action_link {
                ui[link].set_visible(coord_active);
                ui[link].set_enabled(coord_active);
            }
        } else if let Some(link) = cell.action_link {
            ui[link].set_enabled(applies);
        }

        if let Some(binding) = &active {
            show_binding(ui, binding);
            enable_binding(ui, binding, applies);
        }
        if let Some(active) = active {
            if editor.fields.contains_key(&cell.path) {
                editor.fields.insert(cell.path.clone(), active);
            } else {
                bind_field(editor, cell.path.clone(), active);
            }
        }

        if let Some(hint) = editor.hints.get_mut(&cell.path)
            && matches!(hint.kind, HintKind::Choice { .. } | HintKind::Hidden)
        {
            let choice_active = matches!(
                editor.fields.get(&cell.path),
                Some(FieldBinding::Choice { .. })
            );
            if choice_active {
                let labels = match editor.fields.get(&cell.path) {
                    Some(FieldBinding::Choice { labels, .. }) => labels.clone(),
                    _ => presentation.labels.clone(),
                };
                hint.kind = HintKind::Choice { labels };
            } else {
                hint.kind = HintKind::Hidden;
            }
        }
        editor
            .field_meta
            .insert(cell.path.clone(), FieldMeta { label, help });
    }

    refresh_master_detail_presentation(ui, editor, project);

    let owner_table = editor.target.table.clone();
    let mut active_switch: Option<usize> = None;
    for tab in editor.tab_layouts.iter_mut() {
        let mut any_active = tab.sections.is_empty();
        let mut first_reason = String::new();
        for section in &mut tab.sections {
            let schema = project.schema(&section.scheme_table);
            let group_hints = schema.and_then(|schema| schema.group(&section.group_name));
            let group_applies = group_hints
                .map(|group| group.applies_to(&record))
                .unwrap_or(true);
            let mut any_field_applies = false;
            let mut failed_condition: Option<String> = None;
            for item in &section.items {
                let field = match item {
                    TabItem::Scalar(cell) => &cell.field,
                    TabItem::List(cell) => &cell.field,
                };
                if field.applies_to(&record) {
                    any_field_applies = true;
                } else if failed_condition.is_none() {
                    failed_condition = field
                        .hints
                        .applies
                        .as_ref()
                        .map(|condition| condition.field.clone());
                }
            }
            let active = if section.items.is_empty() {
                group_applies
            } else {
                group_applies && any_field_applies
            };
            if !group_applies && failed_condition.is_none() {
                failed_condition = group_hints
                    .and_then(|group| group.applies.as_ref())
                    .map(|condition| condition.field.clone());
            }
            section.collapsed.set(!active);
            if active {
                any_active = true;
                ui[section.collapsed_label].set_visible(false);
            } else {
                let reason =
                    not_used_text(project, &record, failed_condition.as_deref(), &owner_table);
                if first_reason.is_empty() {
                    first_reason = reason.clone();
                }
                ui[section.collapsed_label].set_caption(reason);
            }
        }
        let enabled = any_active;
        let reason = if enabled { String::new() } else { first_reason };
        tab.enabled.set(enabled);
        *tab.disabled_reason.borrow_mut() = reason.clone();
        if let Some(sheet) = tab.sheet {
            ui[sheet].set_enabled(enabled);
            ui[sheet].set_hint(reason.clone());
            if let Some(overlay) = tab.disabled_overlay {
                ui[overlay].set_hint(reason.clone());
                if enabled {
                    ui[overlay].set_visible(false);
                }
            }
        }
    }
    if editor
        .tab_layouts
        .get(editor.active_tab)
        .is_some_and(|tab| !tab.enabled.get())
    {
        active_switch = editor.tab_layouts.iter().position(|tab| tab.enabled.get());
    }
    if let Some(index) = active_switch {
        editor.active_tab = index;
        editor.scroll = editor
            .tab_layouts
            .get(index)
            .map(|tab| tab.scroll)
            .unwrap_or(editor.scroll);
        if let Some(pages) = editor.pages {
            ui[pages].set_selected_index(index);
        }
        let sheets: Vec<(usize, Handle<TabSheet>)> = editor
            .tab_layouts
            .iter()
            .enumerate()
            .filter_map(|(i, tab)| tab.sheet.map(|sheet| (i, sheet)))
            .collect();
        for (i, sheet) in sheets {
            ui[sheet].set_visible(i == index);
        }
    }
}

fn compact_label_caption(full_label: &str) -> String {
    let short = full_label.split_whitespace().next().unwrap_or(full_label);
    format!("{short}:")
}

fn refresh_master_detail_presentation(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
) {
    let keys: Vec<FieldPath> = editor.master_details.keys().cloned().collect();
    let target = editor.target.clone();
    for key in keys {
        let scope_fields = editor
            .grids
            .get(&key)
            .map(|grid| grid.item_fields.clone())
            .unwrap_or_default();
        let Some(detail) = editor.master_details.get(&key).cloned() else {
            continue;
        };
        let selected = detail.selected_row.get();
        let row_record = if selected == usize::MAX {
            None
        } else {
            edit::value_at_editor(
                project,
                &target,
                &FieldPath::new(format!("{}[{selected}]", detail.list_path.as_str())),
            )
            .ok()
            .and_then(|value| match value {
                Value::Struct(record) => Some(record),
                _ => None,
            })
        };
        let condition_record = row_record.clone().unwrap_or_default();
        let has_row = row_record.is_some();

        for cell in &detail.detail_cells {
            let field = &cell.field;
            let applies = has_row && field.applies_to(&condition_record);
            let presentation = field.presentation_for(&condition_record);
            let raw_help = presentation_help(field, &presentation);
            let range_bounds =
                coord_picker::coord_axis_bounds(project, &scope_fields, &condition_record, field)
                    .or_else(|| presentation.int_bounds());
            let is_reference = presentation.reference.is_some()
                || field.reference.is_some()
                || field.element_reference.is_some();
            let help = field_help_with_encoding(&raw_help, field, range_bounds, is_reference);
            let tooltip = field_tooltip_text(&raw_help, field, range_bounds, is_reference);
            let full_label = presentation_label(field, &presentation);
            let compact = compact_label_caption(&full_label);
            let (ref_table, ref_int_id) = match &presentation.reference {
                Some(FieldRef::Table(table)) => (Some(table.clone()), field.reference.is_none()),
                Some(FieldRef::Polymorphic { .. }) | None => (None, false),
            };
            let ref_quest_behavior =
                eostudio_core::quest::is_quest_behavior(&presentation.roles, ref_table.as_deref());
            if let Some(reference) = &cell.variants.reference {
                reference.set_field_enabled(applies);
                reference.set_presentation(ref_table, ref_int_id, ref_quest_behavior);
                reference.set_help(ui, tooltip.clone());
            }
            hide_scalar_variants(ui, &cell.variants);
            let active = binding_for_presentation(
                &cell.variants,
                field,
                &presentation,
                &cell.schema_table,
                project,
                &target,
                &cell.path,
            );
            let active_is_numeric = matches!(
                &active,
                Some(FieldBinding::IntSpin { .. }) | Some(FieldBinding::IntEdit { .. })
            );
            let value = edit::value_at_editor(project, &target, &cell.path).ok();
            let warning = out_of_range_warning(field, value.as_ref(), range_bounds);
            set_scalar_variants_hint(
                ui,
                &cell.variants,
                warning.as_deref().unwrap_or(&tooltip),
                &help,
            );
            if let Some(range) = cell.range
                && let Some(text) = field_range_label(field, range_bounds)
            {
                ui[range].set_caption(text);
                ui[range].set_hint(field_range_hint(field, range_bounds));
            }
            mark_scalar_range_warning(ui, cell, warning.as_deref());
            ui[cell.label].set_caption(compact);
            ui[cell.label].set_hint(tooltip.clone());
            ui[cell.label].set_accessible_description(help.clone());
            ui[cell.label].set_enabled(applies);
            if let Some(unit) = cell.unit {
                let text = presentation_unit(field, &presentation).unwrap_or_default();
                let show = !unit_redundant(&full_label, &text);
                ui[unit].set_caption(text);
                ui[unit].set_visible(show);
                ui[unit].set_enabled(applies);
            }
            if let Some(range) = cell.range {
                let visible = if matches!(field.ty, FieldType::String { .. }) {
                    true
                } else {
                    active_is_numeric
                };
                ui[range].set_visible(false);
                ui[range].set_enabled(applies);
                editor.range_visible.insert(cell.path.clone(), visible);
            }
            if let Some(coord) = &cell.coord {
                let coord_active = applies && coord.is_active(field, &condition_record);
                if let Some(pick) = cell.coord_pick {
                    ui[pick].set_visible(coord_active);
                    ui[pick].set_enabled(coord_active);
                }
                if let Some(link) = cell.action_link {
                    ui[link].set_visible(coord_active);
                    ui[link].set_enabled(coord_active);
                }
            } else if let Some(link) = cell.action_link {
                ui[link].set_enabled(applies);
            }
            if let Some(picker) = cell.picker {
                ui[picker].set_visible(false);
                ui[picker].set_enabled(applies);
            }
            if let Some(browse) = editor.gfx_browse_buttons.get(&cell.path).copied() {
                ui[browse].set_visible(false);
                ui[browse].set_enabled(applies);
            }
            if let Some(binding) = &active {
                show_binding(ui, binding);
                enable_binding(ui, binding, applies);
            }
            if let Some(active) = active {
                if editor.fields.contains_key(&cell.path) {
                    editor.fields.insert(cell.path.clone(), active);
                } else {
                    bind_field(editor, cell.path.clone(), active);
                }
            }
            if let Some(hint) = editor.hints.get_mut(&cell.path)
                && matches!(hint.kind, HintKind::Choice { .. } | HintKind::Hidden)
            {
                let choice_active = matches!(
                    editor.fields.get(&cell.path),
                    Some(FieldBinding::Choice { .. })
                );
                if choice_active {
                    let labels = match editor.fields.get(&cell.path) {
                        Some(FieldBinding::Choice { labels, .. }) => labels.clone(),
                        _ => presentation.labels.clone(),
                    };
                    hint.kind = HintKind::Choice { labels };
                } else {
                    hint.kind = HintKind::Hidden;
                }
            }
            editor.field_meta.insert(
                cell.path.clone(),
                FieldMeta {
                    label: full_label,
                    help,
                },
            );
        }
        for list_ui in &detail.detail_lists {
            let applies = has_row && list_ui.field.applies_to(&condition_record);
            let count = ref_list_count_at(&condition_record, &list_ui.field.name);
            let caption = format!("{} ({count})…", field_label(&list_ui.field));
            if ui[list_ui.button].caption() != caption {
                ui[list_ui.button].set_caption(caption);
            }
            ui[list_ui.button].set_enabled(applies && selected != usize::MAX);
            let _ = list_ui.max_slots;
        }
    }
}

/// Updates master-detail tables and buttons after a grid edit or selection change.
pub(crate) fn refresh_master_detail_ui(ui: &mut Ui<Msg>, editor: &RecordEditor) {
    for detail in editor.master_details.values() {
        if let Some(rect) = ui.widget_rect(detail.list_grid)
            && let Some(grid) = editor.grids.get(&detail.list_path)
        {
            fit_record_grid_columns(
                ui,
                detail.list_grid,
                rect.width,
                rect.height,
                &detail.list_path,
                &grid.columns,
                &grid.user_widths,
            );
        }
    }
}

/// Updates list section captions and section tab captions with the current
/// row counts (`Trades (55)`, `Crafts (12)`).
pub(crate) fn refresh_list_titles(ui: &mut Ui<Msg>, editor: &mut RecordEditor, project: &Project) {
    let target = editor.target.clone();
    let mut updates: Vec<(usize, usize, String)> = Vec::new();
    let mut tab_updates: Vec<(usize, String)> = Vec::new();
    for (tab_index, tab) in editor.tab_layouts.iter().enumerate() {
        let single_list = tab.sections.len() == 1
            && tab.sections[0].items.len() == 1
            && matches!(tab.sections[0].items[0], TabItem::List(_));
        if single_list && tab.sheet.is_some() {
            let TabItem::List(cell) = &tab.sections[0].items[0] else {
                unreachable!("checked list item");
            };
            let count = match edit::value_at_editor(project, &target, &cell.path) {
                Ok(Value::List(rows)) => rows.len(),
                _ => 0,
            };
            let caption = format!("{} ({count})", tab.base_caption);
            if caption != tab.caption {
                tab_updates.push((tab_index, caption));
            }
            continue;
        }
        for (section_index, section) in tab.sections.iter().enumerate() {
            if section.items.len() != 1 {
                continue;
            }
            let TabItem::List(cell) = &section.items[0] else {
                continue;
            };
            let count = match edit::value_at_editor(project, &target, &cell.path) {
                Ok(Value::List(rows)) => rows.len(),
                _ => 0,
            };
            let caption = format!("{} ({count})", section.base_caption);
            if caption != section.caption {
                updates.push((tab_index, section_index, caption));
            }
        }
    }
    for (tab_index, caption) in tab_updates {
        if let Some(tab) = editor.tab_layouts.get_mut(tab_index) {
            tab.caption = caption.clone();
            if let Some(sheet) = tab.sheet {
                ui[sheet].set_caption(caption);
            }
        }
    }
    for (tab_index, section_index, caption) in updates {
        if let Some(section) = editor
            .tab_layouts
            .get_mut(tab_index)
            .and_then(|tab| tab.sections.get_mut(section_index))
        {
            section.caption = caption.clone();
            ui[section.group].set_caption(caption);
        }
    }
    for tab in &mut editor.tab_layouts {
        let Some(control) = tab.section_tabs else {
            continue;
        };
        if tab.section_tab_indices.is_empty() {
            continue;
        }
        let captions: Vec<String> = tab
            .section_tab_indices
            .iter()
            .filter_map(|index| tab.sections.get(*index))
            .map(|section| section.caption.clone())
            .collect();
        let active = tab
            .active_section_tab
            .get()
            .min(captions.len().saturating_sub(1));
        if ui[control].selected_index() != active {
            ui[control].set_selected_index(active);
        }
        ui[control].set_tabs(captions);
    }
}

/// Switches a list section tab on a narrow page.
pub fn select_section_tab(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    tab_index: usize,
    section_index: usize,
) {
    let Some(tab) = editor.tab_layouts.get_mut(tab_index) else {
        return;
    };
    if section_index >= tab.section_tab_indices.len() {
        return;
    }
    tab.active_section_tab.set(section_index);
    if let Some(control) = tab.section_tabs {
        ui[control].set_selected_index(section_index);
    }
    let width = editor.width.get();
    layout_editor_in(ui, editor, width, None);
    refresh_help(ui, editor, project);
}

/// Updates every bound widget from the current project model.
pub fn refresh_record_editor(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    refresh_dynamic_presentation(ui, editor, project);
    let paths: Vec<FieldPath> = editor.fields.keys().cloned().collect();
    for path in &paths {
        if editor.fields.contains_key(path) {
            restore_field_error_text(ui, editor, path);
        }
        if let Some(binding) = editor.fields.get(path) {
            let invalid = editor.field_errors.contains_key(path);
            refresh_binding(ui, &editor.target, project, path, binding, thumbs, invalid);
        }
    }
    refresh_gfx_fields(ui, editor, project, thumbs, None);
    for grid in editor.grids.values() {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    for (path, hint) in &editor.hints {
        refresh_hint(ui, project, &editor.target, path, hint);
    }
    refresh_master_detail_ui(ui, editor);
    if let Some(preview) = &editor.preview {
        preview::refresh_preview(
            ui,
            &editor.target.table,
            &editor.target.key,
            preview,
            project,
        );
    }
    if let Some(curve) = &editor.stat_curve {
        stat_curve::refresh_curve(ui, curve, &editor.target.table, &editor.target.key, project);
    }
    refresh_arena(ui, editor, project, thumbs);
    refresh_error_ui(ui, editor, project);
    let width = editor.width.get();
    refresh_list_titles(ui, editor, project);
    layout_editor(ui, editor, width);
    refresh_help(ui, editor, project);
}

/// Refreshes field values, dynamic type-aware presentation and layout after edits.
pub fn refresh_fields(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    refresh_dynamic_presentation(ui, editor, project);
    let paths: Vec<FieldPath> = editor.fields.keys().cloned().collect();
    for path in &paths {
        if editor.fields.contains_key(path) {
            restore_field_error_text(ui, editor, path);
        }
        if let Some(binding) = editor.fields.get(path) {
            let invalid = editor.field_errors.contains_key(path);
            refresh_binding(ui, &editor.target, project, path, binding, thumbs, invalid);
        }
    }
    refresh_gfx_fields(ui, editor, project, thumbs, None);
    for (path, hint) in &editor.hints {
        refresh_hint(ui, project, &editor.target, path, hint);
    }
    refresh_master_detail_ui(ui, editor);
    if let Some(preview) = &editor.preview {
        preview::refresh_preview(
            ui,
            &editor.target.table,
            &editor.target.key,
            preview,
            project,
        );
    }
    if let Some(curve) = &editor.stat_curve {
        stat_curve::refresh_curve(ui, curve, &editor.target.table, &editor.target.key, project);
    }
    refresh_arena(ui, editor, project, thumbs);
    refresh_error_ui(ui, editor, project);
    let width = editor.width.get();
    refresh_list_titles(ui, editor, project);
    layout_editor(ui, editor, width);
    refresh_help(ui, editor, project);
}

fn refresh_arena(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    if let Some(arena) = editor.arena.as_deref_mut()
        && let Some(source) = editor.bitmaps.as_ref()
    {
        crate::arena_doc::refresh_ui(ui, arena, project, source, thumbs);
    }
}

/// Refreshes only the widgets that depend on one scalar field change
/// (the changed paths plus any polymorphic dependents). Presentation and layout
/// are refreshed in full only when a schema condition on the field changed;
/// list titles, grids and master-detail panes do not depend on scalar values.
pub(crate) fn refresh_after_field_change(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
    changed: &[FieldPath],
) {
    let schema = project.schema(&editor.target.table);
    let controls_presentation = |name: &str| {
        let uses = |schema: &Schema| {
            schema
                .groups
                .values()
                .any(|group| group.applies.as_ref().is_some_and(|c| c.field == name))
                || schema.fields.iter().any(|field| {
                    field
                        .hints
                        .applies
                        .as_ref()
                        .is_some_and(|condition| condition.field == name)
                        || field.hints.cases.iter().any(|case| case.when.field == name)
                })
        };
        schema.is_some_and(uses)
            || project
                .attached_schemas(&editor.target.table)
                .iter()
                .any(|schema| uses(schema))
    };
    if changed
        .iter()
        .any(|path| controls_presentation(path.as_str()))
    {
        refresh_fields(ui, editor, project, thumbs);
        return;
    }
    // Value-dependent tooltips, range labels and out-of-range warnings are
    // computed for the whole editor from the record, so refresh that lightweight
    // presentation step even when no schema condition changed.
    refresh_dynamic_presentation(ui, editor, project);
    let record = project
        .tables
        .get(&editor.target.table)
        .and_then(|records| records.get(&editor.target.key));
    let doll_source_changed = editor.gfx_fields.values().any(|gfx| gfx.doll)
        && changed.iter().any(|path| {
            schema
                .and_then(|schema| schema.field(path.as_str()))
                .is_some_and(|field| field.role(&Role::ItemType))
                || record.is_some_and(|record| {
                    project.item_doll_field(record) == Some(path.as_str())
                        || project.item_gender_field(record) == Some(path.as_str())
                })
        });
    let gfx_changed = doll_source_changed
        || changed
            .iter()
            .any(|path| editor.gfx_fields.contains_key(path));
    for path in changed {
        if let Some(binding) = editor.fields.get(path) {
            let invalid = editor.field_errors.contains_key(path);
            refresh_binding(ui, &editor.target, project, path, binding, thumbs, invalid);
        }
        if let Some(hint) = editor.hints.get(path) {
            refresh_hint(ui, project, &editor.target, path, hint);
        }
    }
    if gfx_changed {
        refresh_gfx_fields(ui, editor, project, thumbs, None);
    }
    if let Some(preview) = &editor.preview {
        preview::refresh_preview(
            ui,
            &editor.target.table,
            &editor.target.key,
            preview,
            project,
        );
    }
    if let Some(curve) = &editor.stat_curve {
        stat_curve::refresh_curve(ui, curve, &editor.target.table, &editor.target.key, project);
    }
    refresh_help(ui, editor, project);
}

/// Refreshes one reference path in another open record editor: a scalar
/// reference field, or the list grid containing the path.
pub(crate) fn refresh_referenced_path(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
    path: &FieldPath,
) {
    if let Some(binding) = editor.fields.get(path) {
        let invalid = editor.field_errors.contains_key(path);
        refresh_binding(ui, &editor.target, project, path, binding, thumbs, invalid);
        if let Some(hint) = editor.hints.get(path) {
            refresh_hint(ui, project, &editor.target, path, hint);
        }
        return;
    }
    let text = path.as_str();
    let grid_path = editor
        .grids
        .keys()
        .filter(|grid| {
            text == grid.as_str()
                || text
                    .strip_prefix(grid.as_str())
                    .is_some_and(|rest| rest.starts_with('[') || rest.starts_with('.'))
        })
        .max_by_key(|grid| grid.as_str().len())
        .cloned();
    if let Some(grid_path) = grid_path {
        let nested: Vec<FieldPath> = editor
            .grids
            .iter()
            .filter(|(_, grid)| {
                grid.parent
                    .as_ref()
                    .is_some_and(|parent| parent.outer_path == grid_path)
            })
            .map(|(nested_path, _)| nested_path.clone())
            .collect();
        if let Some(grid) = editor.grids.get(&grid_path) {
            refresh_grid(ui, &editor.target, project, grid, thumbs);
        }
        for nested_path in nested {
            if let Some(grid) = editor.grids.get(&nested_path) {
                refresh_grid(ui, &editor.target, project, grid, thumbs);
            }
        }
    }
}

/// Updates only one field widget (and any type-dependent presentation).
pub fn refresh_field(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    _path: &FieldPath,
    thumbs: Option<&ThumbService>,
) {
    refresh_fields(ui, editor, project, thumbs);
    let master_paths: Vec<FieldPath> = editor.master_details.keys().cloned().collect();
    for list_path in master_paths {
        if let Some(grid) = editor.grids.get(&list_path) {
            refresh_grid(ui, &editor.target, project, grid, thumbs);
        }
    }
    refresh_master_detail_ui(ui, editor);
}

/// Updates only one list grid, plus any outer grid or nested child grids
/// whose display depends on it.
pub fn refresh_grid_field(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    path: &FieldPath,
    thumbs: Option<&ThumbService>,
) {
    let parent_outer = editor
        .grids
        .get(path)
        .and_then(|grid| grid.parent.as_ref())
        .map(|parent| parent.outer_path.clone());
    if let Some(grid) = editor.grids.get(path) {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    if let Some(outer) = parent_outer
        && let Some(grid) = editor.grids.get(&outer)
    {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    let nested: Vec<FieldPath> = editor
        .grids
        .iter()
        .filter(|(_, grid)| {
            grid.parent
                .as_ref()
                .is_some_and(|parent| parent.outer_path == *path)
        })
        .map(|(nested_path, _)| nested_path.clone())
        .collect();
    for nested_path in nested {
        if let Some(grid) = editor.grids.get(&nested_path) {
            refresh_grid(ui, &editor.target, project, grid, thumbs);
        }
    }
    refresh_master_detail_ui(ui, editor);
    refresh_list_titles(ui, editor, project);
    // Fitting the grid columns to the new cell text (for example the Simulated
    // column after Simulate drops) must also re-run the stretch-name-column
    // layout so no empty filler column is left beside the last column.
    for grid in editor.grids.values() {
        if let Some(rect) = ui.widget_rect(grid.grid)
            && rect.width > 0
            && rect.height > 0
        {
            fit_record_grid_columns(
                ui,
                grid.grid,
                rect.width,
                rect.height,
                &grid.path,
                &grid.columns,
                &grid.user_widths,
            );
        }
    }
    refresh_help(ui, editor, project);
}

/// Moves the selected outer row of every nested list under `outer_path`,
/// updating the shared row cell and the nested grid's current path key.
pub fn select_nested_row(editor: &mut RecordEditor, outer_path: &FieldPath, row: usize) {
    if editor.master_details.contains_key(outer_path) {
        select_master_detail_row(editor, outer_path, row);
    }
    let keys: Vec<FieldPath> = editor.grids.keys().cloned().collect();
    for key in keys {
        let Some(binding) = editor.grids.get(&key) else {
            continue;
        };
        let Some(parent) = binding.parent.clone() else {
            continue;
        };
        if parent.outer_path != *outer_path {
            continue;
        }
        parent.row.set(row);
        let new_path = nested_list_path(outer_path, &parent.field_name, row);
        if new_path == key {
            continue;
        }
        if let Some(mut binding) = editor.grids.remove(&key) {
            binding.path = new_path.clone();
            editor.grids.insert(new_path, binding);
        }
    }
}

/// Reads every outer grid's current caret row and makes its nested grids
/// follow it. Call after programmatic selection changes and undo/redo.
pub fn sync_nested_selection(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    let outers: Vec<(FieldPath, usize)> = editor
        .grids
        .iter()
        .filter(|(_, grid)| grid.parent.is_none())
        .map(|(path, grid)| {
            let row = ui[grid.grid]
                .caret()
                .map(|(row, _)| row)
                .unwrap_or(usize::MAX);
            (path.clone(), row)
        })
        .collect();
    for (path, row) in outers {
        select_nested_row(editor, &path, row);
    }
    sync_master_detail_selection(ui, editor);
}

/// Moves one master-detail selection and rebinds its generated detail form
/// fields from the previously bound row to `row`.
pub(crate) fn select_master_detail_row(
    editor: &mut RecordEditor,
    list_path: &FieldPath,
    row: usize,
) {
    let Some((old_row, selected, names)) = editor.master_details.get(list_path).map(|detail| {
        (
            detail.bound_row.get(),
            detail.selected_row.clone(),
            detail.detail_names.clone(),
        )
    }) else {
        return;
    };
    selected.set(row);
    if row == usize::MAX || row == old_row {
        return;
    }
    for name in &names {
        let old = FieldPath::new(format!("{}[{old_row}].{name}", list_path.as_str()));
        let new = FieldPath::new(format!("{}[{row}].{name}", list_path.as_str()));
        if let Some(binding) = editor.fields.remove(&old) {
            editor.fields.insert(new.clone(), binding);
        }
        if let Some(meta) = editor.field_meta.remove(&old) {
            editor.field_meta.insert(new.clone(), meta);
        }
        if let Some(tab) = editor.field_tabs.remove(&old) {
            editor.field_tabs.insert(new.clone(), tab);
        }
        if let Some(visible) = editor.range_visible.remove(&old) {
            editor.range_visible.insert(new.clone(), visible);
        }
        editor.hints.remove(&old);
        if let Some(picker) = editor.gfx_picker_buttons.remove(&old) {
            editor.gfx_picker_buttons.insert(new.clone(), picker);
        }
        if let Some(browse) = editor.gfx_browse_buttons.remove(&old) {
            editor.gfx_browse_buttons.insert(new.clone(), browse);
        }
        if let Some(gfx) = editor.gfx_fields.remove(&old) {
            editor.gfx_fields.insert(new.clone(), gfx);
        }
        for path in &mut editor.field_order {
            if path == &old {
                *path = new.clone();
            }
        }
    }
    if let Some(detail) = editor.master_details.get_mut(list_path) {
        for cell in &mut detail.detail_cells {
            cell.path =
                FieldPath::new(format!("{}[{row}].{}", list_path.as_str(), cell.field.name));
        }
        detail.bound_row.set(row);
    }
}

/// Reads every master-detail table's caret or selection row and follows it.
pub(crate) fn sync_master_detail_selection(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    let entries: Vec<(FieldPath, Option<usize>, usize)> = editor
        .master_details
        .keys()
        .map(|path| {
            let grid = editor.grids.get(path).map(|grid| grid.grid);
            let row = grid.and_then(|grid| {
                ui[grid]
                    .caret()
                    .map(|(row, _)| row)
                    .or_else(|| ui[grid].selection().map(|((row, _), _)| row))
            });
            let rows = grid.map(|grid| ui[grid].rows()).unwrap_or(0);
            (path.clone(), row, rows)
        })
        .collect();
    for (path, row, rows) in entries {
        let current = editor
            .master_details
            .get(&path)
            .map(|detail| detail.selected_row.get())
            .unwrap_or(usize::MAX);
        if rows == 0 {
            if current != usize::MAX {
                select_master_detail_row(editor, &path, usize::MAX);
            }
            continue;
        }
        let target = row.unwrap_or(current);
        if target != usize::MAX && target < rows && target != current {
            select_master_detail_row(editor, &path, target);
        }
    }
}

/// The current full path of a nested list grid for resolving its row buttons.
pub fn nested_grid_path(
    editor: &RecordEditor,
    outer_path: &FieldPath,
    field_name: &str,
) -> Option<FieldPath> {
    editor
        .grids
        .values()
        .find(|grid| {
            grid.parent.as_ref().is_some_and(|parent| {
                parent.row.get() != usize::MAX
                    && parent.outer_path == *outer_path
                    && parent.field_name == field_name
            })
        })
        .map(|grid| grid.path.clone())
}

/// Updates grid cell images whose thumbnail just finished decoding.
pub fn apply_grid_thumb_ready(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    key: &ThumbKey,
    image: &bevel::Image,
) {
    for grid in editor.grids.values() {
        let icons = grid.cell_icons.borrow();
        for (row, cells) in icons.iter().enumerate() {
            for (col, cell) in cells.iter().enumerate() {
                if cell.as_ref() == Some(key) {
                    ui[grid.grid].set_cell_image(row, col, Some(image.clone()));
                }
            }
        }
    }
}

/// Keyed thumbnail image for one graphic field value, as used by the gfx
/// picker (`gfx_preview::bitmap_thumbnail`), fitted to the inline button height.
pub(crate) fn graphic_field_thumbnail(
    source: &AppBitmapSource,
    gfx_file: &str,
    value: i64,
) -> Option<bevel::Image> {
    if gfx_file == gfx_ids::GFX_NPCS {
        // The inline NPC thumbnail may show the first visible frame of the
        // NPC (walk, then attack) when its standing frame is blank; the live
        // preview stays faithful to the chosen action.
        let (_, image) = crate::gfx_preview::npc_representative_frame_image(source, value)?;
        return Some(fit_image_height(image, GRAPHIC_THUMBNAIL_MAX_HEIGHT));
    }
    let (bitmap, rect) = record_icon_bitmap(gfx_file, value)?;
    let mut crop = rect.map(|rect| {
        (
            rect.x.max(0) as u32,
            rect.y.max(0) as u32,
            rect.width.max(0) as u32,
            rect.height.max(0) as u32,
        )
    });
    if gfx_file == gfx_ids::GFX_EFFECTS
        && crop.is_none()
        && let Ok(effect_id) = u8::try_from(value - 1)
        && let Some(timing) = effect_timing_with(&source.client_tables(), effect_id)
        && let Some((width, height)) = source.size(bitmap)
        && let Some(frame) =
            gfx_ids::effect_frame_rect(width, height, u32::from(timing.frames.max(1)), 0)
    {
        crop = Some((frame.x, frame.y, frame.width, frame.height));
    }
    let native = crate::gfx_preview::bitmap_thumbnail(source, bitmap, crop, None)?;
    Some(fit_image_height(native, GRAPHIC_THUMBNAIL_MAX_HEIGHT))
}

fn doll_field_thumbnail(
    source: &AppBitmapSource,
    project: &Project,
    file: &str,
    value: i64,
) -> Option<Image> {
    let id = u32::try_from(value).ok().filter(|id| *id > 0)?;
    let ids = project.gfx_ids(file);
    let entry = eostudio_core::gfx_lib::group_entries(file, &ids)
        .into_iter()
        .find(|entry| entry.id == id)?;
    let image = crate::gfx_preview::entry_thumbnail(project, source, file, &entry)?;
    Some(fit_image_height(image, GRAPHIC_THUMBNAIL_MAX_HEIGHT))
}

/// Refreshes an inline graphic field's actual resource thumbnail; the library
/// name is in the button tooltip only and the button has no caption text.
fn refresh_gfx_fields(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    _thumbs: Option<&ThumbService>,
    only: Option<&FieldPath>,
) {
    let fallback = eostudio::table_icons::table_icon_in(Some(project), &editor.target.table);
    let record = project
        .tables
        .get(&editor.target.table)
        .and_then(|records| records.get(&editor.target.key));
    for (path, gfx) in &editor.gfx_fields {
        if only.is_some_and(|wanted| wanted != path) {
            continue;
        }
        let value = match edit::value_at_editor(project, &editor.target, path) {
            Ok(Value::Int(value)) => value,
            _ => 0,
        };
        let doll_file = if gfx.doll {
            record.and_then(|record| item_doll_thumbnail_file(record, project))
        } else {
            Some(gfx.gfx_file.clone())
        };
        let hint = match &doll_file {
            Some(file) => format!(
                "{} graphic \u{2014} click to choose a graphic",
                project.gfx_display_name(file)
            ),
            None => "Choose a graphic".to_owned(),
        };
        if ui[gfx.button].hint() != hint {
            ui[gfx.button].set_hint(hint);
        }
        if !ui[gfx.button].caption().is_empty() {
            ui[gfx.button].set_caption("");
        }
        let image = editor
            .bitmaps
            .as_ref()
            .and_then(|source| match &doll_file {
                Some(file) if gfx.doll => doll_field_thumbnail(source, project, file, value),
                Some(file) => graphic_field_thumbnail(source, file, value),
                None => None,
            })
            .unwrap_or_else(|| fallback.clone());
        gfx.image_size
            .set((image.width() as i32, image.height() as i32));
        ui[gfx.button].set_image(Some(image));
    }
}

/// Focuses the form widget for `path`, for "Go to" navigation from the Problems panel.
///
/// Switching to the field's tab happens first. A path inside a list grid
/// (`drops[0].drops[2].rate`) focuses the grid and selects the list row named in the path.
pub fn focus_field(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    path: &FieldPath,
) -> bool {
    let text = path.as_str().to_owned();
    let mut best_grid: Option<(FieldPath, Handle<Grid<Msg>>, usize)> = None;
    for (grid_path, grid) in &editor.grids {
        let matches = text == grid_path.as_str()
            || text
                .strip_prefix(grid_path.as_str())
                .is_some_and(|rest| rest.starts_with('[') || rest.starts_with('.'));
        if matches
            && best_grid
                .as_ref()
                .is_none_or(|(best_path, _, _)| grid_path.as_str().len() > best_path.as_str().len())
        {
            best_grid = Some((grid_path.clone(), grid.grid, grid.tab_index));
        }
    }

    let mut target_tab = editor.field_tabs.get(path).copied();
    if target_tab.is_none()
        && let Some((_, _, tab_index)) = &best_grid
    {
        target_tab = Some(*tab_index);
    }
    if let Some(index) = target_tab
        && editor.active_tab != index
    {
        select_tab(ui, editor, project, index);
    }

    if let Some(binding) = editor.fields.get(path) {
        if editor.field_tabs.contains_key(path) {
            focus_binding(ui, Some(editor.scroll), binding);
        } else {
            focus_binding(ui, None, binding);
        }
        refresh_help(ui, editor, project);
        return true;
    }
    let Some((grid_path, grid_handle, _)) = best_grid else {
        return false;
    };
    ui.focus(grid_handle);
    let rest = &text[grid_path.as_str().len()..];
    if let Some(rest) = rest.strip_prefix('[')
        && let Some((index, _)) = rest.split_once(']')
        && let Ok(row) = index.parse::<usize>()
    {
        ui[grid_handle].set_selected(Some((row, 0)));
    }
    refresh_help(ui, editor, project);
    true
}

/// The focused field path and grid cell in this record form, for navigation history.
pub(crate) fn focused_location(
    ui: &Ui<Msg>,
    editor: &RecordEditor,
) -> (Option<FieldPath>, Option<(usize, usize)>) {
    let Some(id) = ui.focused() else {
        return (None, None);
    };
    for (path, grid) in &editor.grids {
        if id == grid.grid.id() {
            return (Some(path.clone()), ui[grid.grid].caret());
        }
    }
    for (path, binding) in &editor.fields {
        if id == binding_id(binding) {
            return (Some(path.clone()), None);
        }
        if let FieldBinding::Ref { field } = binding
            && [
                field.focus.id(),
                field.link.id(),
                field.drop.id(),
                field.none.id(),
                field.broken.id(),
                field.pick_fix.id(),
                field.clear_fix.id(),
            ]
            .contains(&id)
        {
            return (Some(path.clone()), None);
        }
    }
    (None, None)
}

fn binding_caret(ui: &Ui<Msg>, binding: &FieldBinding) -> Option<usize> {
    match binding {
        FieldBinding::IntSpin { widget } => Some(ui[*widget].caret()),
        FieldBinding::IntEdit { widget } | FieldBinding::Str { widget } => {
            Some(ui[*widget].caret())
        }
        _ => None,
    }
}

fn binding_text(ui: &Ui<Msg>, binding: &FieldBinding) -> Option<String> {
    match binding {
        FieldBinding::IntSpin { widget } => Some(ui[*widget].text().to_owned()),
        FieldBinding::IntEdit { widget } | FieldBinding::Str { widget } => {
            Some(ui[*widget].text().to_owned())
        }
        _ => None,
    }
}

fn set_binding_text(ui: &mut Ui<Msg>, binding: &FieldBinding, text: &str) {
    match binding {
        FieldBinding::IntSpin { widget } => ui[*widget].set_text(text),
        FieldBinding::IntEdit { widget } | FieldBinding::Str { widget } => {
            ui[*widget].set_text(text);
        }
        _ => {}
    }
}

fn restore_field_error_text(ui: &mut Ui<Msg>, editor: &RecordEditor, path: &FieldPath) {
    if !editor.field_errors.contains_key(path) {
        return;
    }
    let (Some(binding), Some(text)) = (
        editor.fields.get(path).cloned(),
        editor.field_error_texts.get(path).cloned(),
    ) else {
        return;
    };
    set_binding_text(ui, &binding, &text);
}

fn set_binding_caret(ui: &mut Ui<Msg>, binding: &FieldBinding, caret: usize) {
    match binding {
        FieldBinding::IntSpin { widget } => {
            let len = ui[*widget].text().chars().count();
            ui[*widget].set_caret(caret.min(len));
        }
        FieldBinding::IntEdit { widget } | FieldBinding::Str { widget } => {
            let len = ui[*widget].text().chars().count();
            let caret = caret.min(len);
            ui[*widget].set_selection(caret, caret);
        }
        _ => {}
    }
}

/// Saves the focused field or grid cell, text caret and active tab scroll.
pub(crate) fn capture_focus_memory(ui: &Ui<Msg>, editor: &mut RecordEditor) {
    let tab_index = editor.active_tab;
    let scroll = editor
        .tab_layouts
        .get(tab_index)
        .map(|tab| ui[tab.scroll].scroll_position())
        .unwrap_or_default();
    if let Some(memory) = editor.tab_memory.get_mut(&tab_index) {
        memory.scroll = scroll;
    }
    let (field, cell) = focused_location(ui, editor);
    let Some(path) = field else {
        return;
    };
    let caret = if cell.is_none() {
        editor
            .fields
            .get(&path)
            .and_then(|binding| binding_caret(ui, binding))
    } else {
        None
    };
    editor.tab_memory.insert(
        tab_index,
        FocusMemory {
            field: Some(path),
            cell,
            caret,
            scroll,
            recorded: true,
        },
    );
}

/// Restores the active tab's remembered field or grid cell, caret and scroll.
pub(crate) fn restore_tab_memory(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
) -> bool {
    let tab_index = editor.active_tab;
    let Some(memory) = editor.tab_memory.get(&tab_index).cloned() else {
        return false;
    };
    if !memory.recorded {
        return false;
    }
    let mut restored = false;
    if let Some(path) = &memory.field {
        if let Some(grid_handle) = editor
            .grids
            .iter()
            .find(|(grid_path, _)| *grid_path == path)
            .map(|(_, grid)| grid.grid)
        {
            ui.focus(grid_handle);
            if let Some(cell) = memory.cell {
                ui[grid_handle].set_selected(Some(cell));
            }
            refresh_help_for_focus(ui, editor, ui.focused());
            restored = true;
        } else if let Some(binding) = editor.fields.get(path).cloned() {
            if let Some(tab) = editor.tab_layouts.get(tab_index) {
                focus_binding(ui, Some(tab.scroll), &binding);
            } else {
                focus_binding(ui, None, &binding);
            }
            if let Some(caret) = memory.caret {
                set_binding_caret(ui, &binding, caret);
            }
            refresh_help_for_focus(ui, editor, ui.focused());
            restored = true;
        }
    }
    if let Some(tab) = editor.tab_layouts.get(tab_index) {
        ui[tab.scroll].set_scroll_position(memory.scroll);
    }
    let _ = project;
    restored
}

/// Restores a record document when it gains focus again: the first field only
/// on the first open, otherwise the remembered field/cell, caret and scroll.
pub(crate) fn restore_document_focus(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
) -> bool {
    if !editor.initial_focus_done.get() {
        editor.initial_focus_done.set(true);
        return focus_first_field(ui, editor);
    }
    if restore_tab_memory(ui, editor, project) {
        refresh_help(ui, editor, project);
        true
    } else {
        false
    }
}

/// Restores a record document's remembered field or grid cell before falling
/// back to its first field.
pub(crate) fn restore_location(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    field: Option<&FieldPath>,
    cell: Option<(usize, usize)>,
) -> bool {
    if let Some(path) = field {
        if let Some(tab_index) = editor.field_tabs.get(path).copied()
            && editor.active_tab != tab_index
        {
            select_tab(ui, editor, project, tab_index);
        }
        if editor.fields.contains_key(path) && focus_field(ui, editor, project, path) {
            return true;
        }
        let grid = editor
            .grids
            .iter()
            .find(|(grid_path, _)| *grid_path == path)
            .map(|(_, grid)| (grid.tab_index, grid.grid));
        if let Some((tab_index, grid_handle)) = grid {
            if editor.active_tab != tab_index {
                select_tab(ui, editor, project, tab_index);
            }
            if let Some(tab) = editor.tab_layouts.get(tab_index) {
                focus_and_reveal(ui, tab.scroll, grid_handle);
            } else {
                ui.focus(grid_handle);
            }
            if let Some(cell) = cell {
                ui[grid_handle].set_selected(Some(cell));
            }
            refresh_help_for_focus(ui, editor, ui.focused());
            return true;
        }
    }
    focus_first_field(ui, editor)
}

/// Focuses the first field of the record form and scrolls it into view.
pub fn focus_first_field(ui: &mut Ui<Msg>, editor: &mut RecordEditor) -> bool {
    for path in &editor.field_order {
        if let Some(binding) = editor.fields.get(path) {
            let scroll = if editor.field_tabs.contains_key(path) {
                Some(editor.scroll)
            } else {
                None
            };
            focus_binding(ui, scroll, binding);
            refresh_help_for_focus(ui, editor, ui.focused());
            return true;
        }
    }
    false
}

fn focus_binding(ui: &mut Ui<Msg>, scroll: Option<Handle<ScrollBox>>, binding: &FieldBinding) {
    match binding {
        FieldBinding::IntSpin { widget } => focus_widget_maybe_scroll(ui, scroll, *widget),
        FieldBinding::IntEdit { widget } => focus_widget_maybe_scroll(ui, scroll, *widget),
        FieldBinding::Str { widget } => focus_widget_maybe_scroll(ui, scroll, *widget),
        FieldBinding::Bool { widget } => focus_widget_maybe_scroll(ui, scroll, *widget),
        FieldBinding::Checkbox { widget } => focus_widget_maybe_scroll(ui, scroll, *widget),
        FieldBinding::Enum { widget, .. } | FieldBinding::Choice { widget, .. } => {
            focus_widget_maybe_scroll(ui, scroll, *widget)
        }
        FieldBinding::Ref { field } => focus_widget_maybe_scroll(ui, scroll, field.focus),
    }
}

fn focus_widget_maybe_scroll<W: Widget<Msg>>(
    ui: &mut Ui<Msg>,
    scroll: Option<Handle<ScrollBox>>,
    widget: Handle<W>,
) {
    match scroll {
        Some(scroll) => focus_and_reveal(ui, scroll, widget),
        None => ui.focus(widget),
    }
}

/// Focuses a widget inside the record form's scroll box and scrolls it into view.
pub fn focus_and_reveal<W: Widget<Msg>>(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    widget: Handle<W>,
) {
    let before = ui[scroll].scroll_position();
    ui.focus(widget);
    // bevel scrolls a focused child into view itself when its layout is current; only
    // apply the app-side fallback when it did not move the scroll box.
    if ui[scroll].scroll_position() == before {
        ensure_widget_visible(ui, scroll, widget);
    }
}

/// How far a viewport must scroll to reveal `target` with `margin` pixels of room.
/// Returns `None` when the target is already fully visible.
fn reveal_delta(viewport: Rect, target: Rect, margin: i32) -> Option<Point> {
    let left = viewport.x + margin;
    let right = viewport.right() - margin;
    let top = viewport.y + margin;
    let bottom = viewport.bottom() - margin;
    let mut dx = 0;
    let mut dy = 0;
    if target.x < left {
        dx = target.x - left;
    } else if target.right() > right {
        dx = target.right() - right;
    }
    if target.y < top {
        dy = target.y - top;
    } else if target.bottom() > bottom {
        dy = target.bottom() - bottom;
    }
    (dx != 0 || dy != 0).then_some(Point::new(dx, dy))
}

/// Scrolls the record form's `scroll` box just enough to show `widget` (with a small margin),
/// as VCL's `AutoScrollInView` does for programmatic focus changes.
pub fn ensure_widget_visible<W: Widget<Msg>>(
    ui: &mut Ui<Msg>,
    scroll: Handle<ScrollBox>,
    widget: Handle<W>,
) {
    let (Some(viewport), Some(target)) = (ui.widget_rect(scroll), ui.widget_rect(widget)) else {
        return;
    };
    let Some(delta) = reveal_delta(viewport, target, FOCUS_MARGIN) else {
        return;
    };
    let position = ui[scroll].scroll_position();
    ui[scroll].set_scroll_position(Point::new(
        (position.x + delta.x).max(0),
        (position.y + delta.y).max(0),
    ));
}

/// One scalar field's layout info for an error lookup.
fn scalar_cells(editor: &RecordEditor) -> Vec<ScalarCell> {
    let mut cells = editor.header_layout.cells.clone();
    for tab in &editor.tab_layouts {
        for section in &tab.sections {
            for item in &section.items {
                if let TabItem::Scalar(cell) = item {
                    cells.push(cell.clone());
                }
            }
        }
    }
    for detail in editor.master_details.values() {
        cells.extend(detail.detail_cells.iter().cloned());
    }
    cells
}

/// Applies each field's kept invalid-input message inline beside the field
/// (replacing the dim range hint while the error is shown).
fn refresh_error_ui(ui: &mut Ui<Msg>, editor: &mut RecordEditor, _project: &Project) {
    for cell in scalar_cells(editor) {
        if let Some(message) = editor.field_errors.get(&cell.path).cloned() {
            ui[cell.error].set_caption(message.clone());
            ui[cell.error].set_hint(message.clone());
            ui[cell.error].set_visible(true);
            ui[cell.label].set_text_color(Some(TextColor::Role(ColorRole::ErrorText)));
            if let Some(range) = cell.range {
                ui[range].set_visible(false);
            }
            set_scalar_variants_hint(ui, &cell.variants, &message, &message);
            if let Some(reference) = &cell.variants.reference {
                reference.set_help(ui, message);
            }
        } else {
            ui[cell.error].set_visible(false);
            ui[cell.error].set_caption("");
            ui[cell.error].set_hint("");
        }
    }
}

/// Records or clears the inline error for one field. The typed invalid text
/// stays in its widget until the user corrects or cancels it.
pub(crate) fn set_field_error(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    path: &FieldPath,
    message: Option<String>,
) {
    let had = editor.field_errors.remove(path).is_some();
    if message.is_none() && !had && !editor.field_error_texts.contains_key(path) {
        return;
    }
    if let Some(message) = message {
        if let Some(text) = editor
            .fields
            .get(path)
            .and_then(|binding| binding_text(ui, binding))
        {
            editor.field_error_texts.insert(path.clone(), text);
        }
        editor.field_errors.insert(path.clone(), message);
    } else {
        editor.field_error_texts.remove(path);
        if had {
            refresh_dynamic_presentation(ui, editor, project);
        }
    }
    refresh_error_ui(ui, editor, project);
    let width = editor.width.get();
    layout_editor(ui, editor, width);
}

/// The inline error on `path`, if that field currently holds invalid input.
#[allow(dead_code)]
pub fn field_error<'a>(editor: &'a RecordEditor, path: &FieldPath) -> Option<&'a str> {
    editor.field_errors.get(path).map(String::as_str)
}

/// Whether any field or grid cell holds invalid input that blocks saving.
pub fn has_invalid_input(editor: &RecordEditor) -> bool {
    !editor.field_errors.is_empty()
        || editor
            .grids
            .values()
            .any(|grid| !grid.errors.borrow().is_empty())
}

/// Keeps invalid text in a grid cell with `message` as its tooltip.
pub(crate) fn set_grid_cell_error(
    editor: &mut RecordEditor,
    path: &FieldPath,
    row: usize,
    col: usize,
    text: String,
    message: String,
) {
    if let Some(grid) = editor.grids.get_mut(path) {
        grid.errors
            .borrow_mut()
            .insert((row, col), CellError { text, message });
    }
}

/// Clears one grid cell's kept invalid input.
pub(crate) fn clear_grid_cell_error(
    editor: &mut RecordEditor,
    path: &FieldPath,
    row: usize,
    col: usize,
) {
    if let Some(grid) = editor.grids.get_mut(path) {
        grid.errors.borrow_mut().remove(&(row, col));
    }
}

/// Clears every kept invalid cell in a list grid (for example after a
/// structural add/remove or undo).
pub(crate) fn clear_grid_errors(editor: &mut RecordEditor, path: &FieldPath) {
    if let Some(grid) = editor.grids.get_mut(path) {
        grid.errors.borrow_mut().clear();
    }
}

fn master_detail_row_for_path(
    editor: &RecordEditor,
    path: &FieldPath,
) -> Option<(FieldPath, usize)> {
    let text = path.as_str();
    for list_path in editor.master_details.keys() {
        let prefix = format!("{}[", list_path.as_str());
        let Some(rest) = text.strip_prefix(&prefix) else {
            continue;
        };
        let Some((row, _)) = rest.split_once(']') else {
            continue;
        };
        let Ok(row) = row.parse::<usize>() else {
            continue;
        };
        return Some((list_path.clone(), row));
    }
    None
}

/// Focuses the first field or grid cell holding an invalid value, switching
/// to its tab and revealing it. Returns whether one was focused./// Focuses the first field or grid cell holding an invalid value, switching
/// to its tab and revealing it. Returns whether one was focused.
pub(crate) fn focus_first_invalid(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
) -> bool {
    let mut field_order = editor.field_order.clone();
    for path in editor.field_errors.keys() {
        if !field_order.contains(path) {
            field_order.push(path.clone());
        }
    }
    for path in field_order {
        if !editor.field_errors.contains_key(&path) {
            continue;
        }
        if let Some((list_path, row)) = master_detail_row_for_path(editor, &path) {
            let current = editor
                .master_details
                .get(&list_path)
                .map(|detail| detail.bound_row.get());
            if current != Some(row) {
                select_master_detail_row(editor, &list_path, row);
                if let Some(grid) = editor.grids.get(&list_path).map(|grid| grid.grid) {
                    ui[grid].set_selected(Some((row, 0)));
                }
                let names: Vec<String> = editor
                    .master_details
                    .get(&list_path)
                    .map(|detail| detail.detail_names.clone())
                    .unwrap_or_default();
                let bindings: Vec<(FieldPath, FieldBinding)> = names
                    .iter()
                    .filter_map(|name| {
                        let field_path =
                            FieldPath::new(format!("{}[{row}].{name}", list_path.as_str()));
                        editor
                            .fields
                            .get(&field_path)
                            .cloned()
                            .map(|binding| (field_path, binding))
                    })
                    .collect();
                for (field_path, binding) in bindings {
                    let invalid = editor.field_errors.contains_key(&field_path);
                    if invalid {
                        restore_field_error_text(ui, editor, &field_path);
                    } else {
                        refresh_binding(
                            ui,
                            &editor.target,
                            project,
                            &field_path,
                            &binding,
                            None,
                            false,
                        );
                    }
                }
                refresh_error_ui(ui, editor, project);
            }
        }
        if let Some(tab) = editor.field_tabs.get(&path).copied()
            && editor.active_tab != tab
        {
            select_tab(ui, editor, project, tab);
        }
        restore_field_error_text(ui, editor, &path);
        let binding = editor.fields.get(&path).cloned();
        if let Some(binding) = binding {
            let scroll = if editor.field_tabs.contains_key(&path) {
                Some(editor.scroll)
            } else {
                None
            };
            focus_binding(ui, scroll, &binding);
            refresh_help(ui, editor, project);
            return true;
        }
    }
    let first_grid = editor.grids.values().find_map(|grid| {
        let cell = grid.errors.borrow().keys().next().copied()?;
        Some((grid.tab_index, grid.grid, cell))
    });
    let Some((tab_index, grid, cell)) = first_grid else {
        return false;
    };
    if editor.active_tab != tab_index {
        select_tab(ui, editor, project, tab_index);
    }
    if let Some(tab) = editor.tab_layouts.get(tab_index) {
        focus_and_reveal(ui, tab.scroll, grid);
    } else {
        ui.focus(grid);
    }
    ui[grid].set_selected(Some(cell));
    refresh_help(ui, editor, project);
    true
}

fn refresh_binding(
    ui: &mut Ui<Msg>,
    target: &RecordRef,
    project: &Project,
    path: &FieldPath,
    binding: &FieldBinding,
    thumbs: Option<&ThumbService>,
    invalid: bool,
) {
    if invalid {
        return;
    }
    match binding {
        FieldBinding::IntSpin { widget } => {
            if let Ok(Value::Int(number)) = edit::value_at_editor(project, target, path)
                && let Ok(number) = i32::try_from(number)
            {
                // The spin range is the encoding capacity, so a valid stored
                // value is always shown exactly as stored.
                ui[*widget].set_value(number);
            }
        }
        FieldBinding::IntEdit { widget } => {
            if let Ok(value) = edit::value_at_editor(project, target, path)
                && let Value::Int(number) = value
            {
                let text = number.to_string();
                if ui[*widget].text() != text {
                    ui[*widget].set_text(text);
                }
            }
        }
        FieldBinding::Str { widget } => {
            if let Ok(Value::Str(text)) = edit::value_at_editor(project, target, path)
                && ui[*widget].text() != text
            {
                ui[*widget].set_text(text);
            }
        }
        FieldBinding::Bool { widget } => {
            if let Ok(Value::Bool(checked)) = edit::value_at_editor(project, target, path)
                && ui[*widget].is_checked() != checked
            {
                ui[*widget].set_checked(checked);
            }
        }
        FieldBinding::Checkbox { widget } => {
            let checked = match edit::value_at_editor(project, target, path) {
                Ok(Value::Int(number)) => number != 0,
                Ok(Value::Bool(flag)) => flag,
                _ => false,
            };
            if ui[*widget].is_checked() != checked {
                ui[*widget].set_checked(checked);
            }
        }
        FieldBinding::Enum {
            widget,
            schema_table,
            enum_name,
        } => {
            let project_schema = project.schema(schema_table);
            let variants = project_schema
                .and_then(|schema| schema.enum_def(enum_name))
                .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let labels = project_schema
                .map(|schema| crate::display::enum_display_labels(schema, enum_name, &variants))
                .unwrap_or_else(|| variants.clone());
            let value = edit::value_at_editor(project, target, path).ok();
            let (items, selected) = enum_items(&labels, &variants, value.as_ref());
            ui[*widget].set_items(items);
            ui[*widget].set_selected(selected);
        }
        FieldBinding::Choice { widget, labels } => {
            let value = match edit::value_at_editor(project, target, path) {
                Ok(Value::Int(number)) => Some(number),
                Ok(Value::Bool(flag)) => Some(i64::from(flag)),
                _ => None,
            };
            let selected = match value {
                Some(number) if number >= 0 && (number as usize) < labels.len() => {
                    Some(number as usize)
                }
                Some(_) if !labels.is_empty() => Some(labels.len() - 1),
                _ => None,
            };
            ui[*widget].set_items(labels.clone());
            ui[*widget].set_selected(selected);
        }
        FieldBinding::Ref { field } => {
            ref_field::refresh_ref_field(ui, field, target, project, path, thumbs);
        }
    }
}

fn refresh_hint(
    ui: &mut Ui<Msg>,
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    hint: &HintBinding,
) {
    let value = edit::value_at_editor(project, target, path).ok();
    if let Some(result) = compute_hint(&hint.kind, value.as_ref()) {
        let label = hint.label;
        ui[label].set_caption(result.text);
        ui[label].set_text_color(Some(if result.warn {
            TextColor::Role(ColorRole::ErrorText)
        } else {
            TextColor::Role(ColorRole::GrayText)
        }));
        ui[label].set_visible(true);
    } else {
        ui[hint.label].set_visible(false);
    }
}

fn outer_row_caption(
    project: &Project,
    target: &RecordRef,
    parent: &NestedListBinding,
    row: usize,
) -> String {
    let Some(field) = &parent.outer_caption_field else {
        return format!("row {}", row + 1);
    };
    let path = parent.outer_path.index(row).field(&field.name);
    if let Ok(Some(info)) = edit::reference_info(project, target, &path) {
        return format_ref_value(
            project,
            info.table.as_deref(),
            &info.value,
            info.quest_behavior,
        )
        .0;
    }
    match edit::value_at_editor(project, target, &path) {
        Ok(Value::Str(text)) if !text.is_empty() => text,
        _ => format!("row {}", row + 1),
    }
}

fn row_is_empty(item_fields: &[Field], row: &Value) -> bool {
    match row {
        Value::Struct(record) => item_fields
            .iter()
            .all(|field| value_is_empty(record.get(&field.name))),
        other => value_is_empty(Some(other)),
    }
}

fn value_is_empty(value: Option<&Value>) -> bool {
    match value {
        None => true,
        Some(Value::Int(0)) => true,
        Some(Value::Str(text)) => text.is_empty(),
        Some(Value::Bool(false)) => true,
        Some(Value::Ref(RefValue::None)) => true,
        Some(Value::Ref(RefValue::Key(key))) => key.as_str().is_empty(),
        _ => false,
    }
}

/// Resolves the target table of a grid reference column, including a nested
/// slot field or a polymorphic reference.
pub(crate) fn grid_column_reference_table(
    schema: Option<&Schema>,
    item_fields: &[Field],
    column: &GridColumnSpec,
    row: &Value,
) -> Option<String> {
    let field = column.field.as_ref()?;
    if let Some(FieldRef::Table(table)) = &field.reference {
        return Some(table.clone());
    }
    let schema = schema?;
    let scope = column.scope_fields(item_fields);
    let owner = column.owner_record(row);
    if let Some(record) = owner {
        edit::field_reference_table(field, scope, schema, record)
    } else {
        None
    }
}

/// Whether a reference value points at no record (empty reference or zero id).
pub(crate) fn reference_value_is_empty(value: &Value) -> bool {
    match value {
        Value::Ref(RefValue::None) => true,
        Value::Ref(RefValue::Key(key)) => key.as_str().is_empty(),
        Value::Int(0) => true,
        _ => false,
    }
}

/// Schema bounds of a slot's amount field.
pub(crate) fn slot_amount_bounds(slot: &SlotColumn) -> (i64, i64) {
    match slot.amount_field.as_ref().map(|field| &field.ty) {
        Some(FieldType::Int { min, max }) => (*min, *max),
        _ => (0, i64::MAX),
    }
}

/// The slot amount after an item-cell edit, or `None` when the amount stays
/// unchanged. Setting an item in an empty slot sets amount 1 (clamped to the
/// field's bounds) only when no positive amount is already set; clearing the
/// item clears the amount.
pub(crate) fn slot_amount_after_item_change(
    old_item: Option<&Value>,
    new_item: &Value,
    old_amount: i64,
    amount_min: i64,
    amount_max: i64,
) -> Option<i64> {
    let old_empty = old_item.is_none_or(reference_value_is_empty);
    let new_empty = reference_value_is_empty(new_item);
    let desired = if new_empty {
        0
    } else if old_empty {
        if old_amount > 0 {
            return None;
        }
        let (lo, hi) = (amount_min.min(amount_max), amount_min.max(amount_max));
        1_i64.clamp(lo, hi)
    } else {
        return None;
    };
    (desired != old_amount).then_some(desired)
}

/// Whether the item reference of a slot column is empty (the slot is unused).
fn slot_item_is_empty(column: &GridColumnSpec, row: &Value) -> bool {
    let Some(slot) = &column.slot else {
        return false;
    };
    let Some(path) = slot.item_path() else {
        return false;
    };
    row_value_at(row, &path).is_none_or(reference_value_is_empty)
}

/// Same-named reference labels for one grid refresh, built lazily per table so
/// duplicate record names are told apart everywhere with the shared helper.
struct ChoiceLabelCache<'a> {
    project: &'a Project,
    tables: HashMap<String, HashMap<Key, String>>,
}

impl<'a> ChoiceLabelCache<'a> {
    fn new(project: &'a Project) -> Self {
        Self {
            project,
            tables: HashMap::new(),
        }
    }

    fn ensure(&mut self, table: &str) {
        if self.tables.contains_key(table) {
            return;
        }
        let keys: Vec<Key> = match table {
            "maps" => self.project.map_documents.keys().cloned().collect(),
            "quests" => self.project.quests.keys().cloned().collect(),
            _ => self
                .project
                .tables
                .get(table)
                .map(|records| records.keys().cloned().collect())
                .unwrap_or_default(),
        };
        let mut names: HashMap<String, Vec<Key>> = HashMap::new();
        for key in &keys {
            let name = crate::display::record_name(self.project, table, key).to_lowercase();
            names.entry(name).or_default().push(key.clone());
        }
        let mut labels: HashMap<Key, String> = HashMap::with_capacity(keys.len());
        for group in names.into_values() {
            if group.len() <= 1 {
                if let Some(key) = group.first() {
                    labels.insert(
                        key.clone(),
                        crate::display::record_name(self.project, table, key),
                    );
                }
            } else {
                for (key, label) in
                    crate::display::record_choice_labels(self.project, table, &group)
                {
                    labels.insert(key, label);
                }
            }
        }
        self.tables.insert(table.to_owned(), labels);
    }

    fn label(&mut self, table: &str, key: &Key) -> String {
        self.ensure(table);
        self.tables
            .get(table)
            .and_then(|labels| labels.get(key))
            .cloned()
            .unwrap_or_else(|| record_display_name(self.project, table, key))
    }

    fn label_for_value(&mut self, table: &str, value: Option<&Value>) -> Option<String> {
        match value? {
            Value::Ref(RefValue::Key(key)) => Some(self.label(table, key)),
            Value::Int(number) if *number > 0 => {
                let id = u32::try_from(*number).ok()?;
                let key = self.project.lock.table(table)?.key_of(id)?.clone();
                Some(self.label(table, &key))
            }
            _ => None,
        }
    }
}

pub(crate) fn refresh_grid(
    ui: &mut Ui<Msg>,
    target: &RecordRef,
    project: &Project,
    grid: &GridBinding,
    thumbs: Option<&ThumbService>,
) {
    let rows = if let Some(parent) = &grid.parent {
        let row = parent.row.get();
        let enabled = row != usize::MAX;
        for button in [parent.add, parent.remove, parent.up, parent.down]
            .into_iter()
            .flatten()
        {
            ui[button].set_enabled(enabled);
        }
        if row == usize::MAX {
            ui[parent.label].set_caption(format!("{} of (no row selected)", parent.list_label));
            ui[grid.grid].set_cells(Vec::<Vec<String>>::new());
            ui[grid.grid].set_hint("");
            *grid.cell_icons.borrow_mut() = Vec::new();
            return;
        }
        let caption = outer_row_caption(project, target, parent, row);
        ui[parent.label].set_caption(format!("{} of {caption}", parent.list_label));
        match edit::value_at_editor(project, target, &grid.path) {
            Ok(Value::List(rows)) => rows,
            _ => Vec::new(),
        }
    } else {
        match edit::value_at_editor(project, target, &grid.path) {
            Ok(Value::List(rows)) => rows,
            _ => Vec::new(),
        }
    };
    let schema = project.schema(&grid.schema_table);
    let rules = drop_rules(&grid.item_fields, &rows);
    let has_drop_chance = grid.columns.iter().any(|column| {
        matches!(
            column.computed,
            Some(ComputedColumn::DropRatePercent { .. })
        )
    });
    let effective_rates = if has_drop_chance {
        let stored: Vec<u32> = rules
            .iter()
            .map(|rule| rule.rate.clamp(0, i64::from(u32::MAX)) as u32)
            .collect();
        drops::effective_drop_rates(&stored)
    } else {
        Vec::new()
    };
    let has_min_amount_role = grid
        .item_fields
        .iter()
        .any(|field| field.role(&Role::MinAmount));
    let simulation = {
        let mut stored = grid.simulated.borrow_mut();
        if stored.as_ref().is_some_and(|saved| saved.rules != rules) {
            *stored = None;
        }
        stored.as_ref().map(|saved| saved.result.clone())
    };
    let mut label_cache = ChoiceLabelCache::new(project);
    let mut cells: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    let mut icons: Vec<Vec<Option<ThumbKey>>> = Vec::with_capacity(rows.len());
    let mut images: Vec<Vec<Option<bevel::Image>>> = Vec::with_capacity(rows.len());
    let mut errors: Vec<Vec<bool>> = Vec::with_capacity(rows.len());
    let mut warnings: Vec<Vec<Option<String>>> = Vec::with_capacity(rows.len());
    for (row_index, row) in rows.iter().enumerate() {
        let mut row_text = Vec::with_capacity(grid.columns.len());
        let mut row_icons = Vec::with_capacity(grid.columns.len());
        let mut row_images = Vec::with_capacity(grid.columns.len());
        let mut row_errors = Vec::with_capacity(grid.columns.len());
        let mut row_warnings = Vec::with_capacity(grid.columns.len());
        let drop_issue = if has_drop_chance && let Some(rule) = rules.get(row_index) {
            let effective = effective_rates
                .get(row_index)
                .copied()
                .map(i64::from)
                .unwrap_or(rule.rate);
            if effective < rule.rate {
                if effective == 0 {
                    Some("This row never drops: earlier drops already cover 100%.".to_owned())
                } else {
                    let covered: i64 = rules[..row_index].iter().map(|rule| rule.rate).sum();
                    Some(format!(
                        "Drops at {} instead of {}: the rows above already use {}.",
                        drops::format_percent(effective),
                        drops::format_percent(rule.rate),
                        drops::format_percent(covered)
                    ))
                }
            } else if rule.rate <= 0 {
                Some("This row never drops: its chance is 0.".to_owned())
            } else if has_min_amount_role && rule.min_amount <= 0 {
                Some("This row never drops: its minimum amount is 0.".to_owned())
            } else {
                None
            }
        } else {
            None
        };
        if grid.fixed_len.is_some() && row_is_empty(&grid.item_fields, row) {
            for index in 0..grid.columns.len() {
                row_text.push(if index == 0 {
                    "(empty slot)".to_owned()
                } else {
                    String::new()
                });
                row_icons.push(None);
                row_images.push(None);
                row_errors.push(false);
                row_warnings.push(None);
            }
            cells.push(row_text);
            icons.push(row_icons);
            images.push(row_images);
            errors.push(row_errors);
            warnings.push(row_warnings);
            continue;
        }
        for column in &grid.columns {
            let text;
            let mut icon_key = None;
            let mut image = None;
            let mut error = false;
            let mut warning = None;
            if let Some(computed) = &column.computed {
                match computed {
                    ComputedColumn::DropRatePercent { field } => {
                        text = match row {
                            Value::Struct(record) => match record.get(field) {
                                Some(Value::Int(rate)) => {
                                    let shown = effective_rates
                                        .get(row_index)
                                        .copied()
                                        .map(i64::from)
                                        .unwrap_or(*rate);
                                    drops::format_percent(shown)
                                }
                                _ => String::new(),
                            },
                            _ => String::new(),
                        };
                    }
                    ComputedColumn::SimulatedDropPercent => {
                        text = simulation.as_ref().map_or_else(
                            || "\u{2014}".to_owned(),
                            |result| format!("{:.2}%", result.row_percent(row_index)),
                        );
                    }
                    ComputedColumn::NestedListSummary {
                        field,
                        reference_field,
                        amount_field,
                        target_table,
                    } => {
                        text = nested_list_summary_text(
                            project,
                            row,
                            field,
                            reference_field,
                            amount_field.as_deref(),
                            target_table,
                        );
                    }
                    ComputedColumn::StatRequirementsSummary => {
                        text = stat_requirements_summary(row, &grid.item_fields);
                    }
                    ComputedColumn::RefListCount { field } => {
                        let count = ref_list_count(row, field);
                        text = if count == 0 {
                            "\u{2014}".to_owned()
                        } else {
                            count.to_string()
                        };
                    }
                }
            } else if let Some(field) = &column.field {
                let value = column.row_value(row);
                let owner = column.owner_record(row);
                let target_table = if column.reference {
                    grid_column_reference_table(schema, &grid.item_fields, column, row)
                } else {
                    None
                };
                if column.reference {
                    let quiet = column.slot.as_ref().is_some_and(|slot| {
                        (slot.is_item && value_is_empty(value))
                            || (slot.is_amount && slot_item_is_empty(column, row))
                    });
                    if quiet {
                        text = String::new();
                    } else {
                        let label = target_table
                            .as_deref()
                            .and_then(|table| label_cache.label_for_value(table, value));
                        let quest_behavior = owner.is_some_and(|record| {
                            eostudio_core::quest::is_quest_behavior(
                                field.roles_for(record),
                                target_table.as_deref(),
                            )
                        });
                        let cell = grid_ref_cell(
                            project,
                            target_table.as_deref(),
                            value,
                            quest_behavior,
                            thumbs,
                            label,
                        );
                        text = cell.text;
                        icon_key = cell.icon_key;
                        image = cell.image;
                        error = cell.error;
                    }
                } else {
                    let presentation = owner
                        .map(|record| field.presentation_for(record))
                        .unwrap_or_else(|| field.presentation_for(&Record::default()));
                    let quiet_amount = column.slot.as_ref().is_some_and(|slot| slot.is_amount)
                        && slot_item_is_empty(column, row);
                    if quiet_amount {
                        text = String::new();
                    } else if let Some(Value::Int(0)) = value {
                        if presentation
                            .roles
                            .iter()
                            .any(|role| matches!(role, Role::BuyPrice))
                        {
                            text = "Not sold".to_owned();
                        } else if presentation
                            .roles
                            .iter()
                            .any(|role| matches!(role, Role::SellPrice))
                        {
                            text = "Not bought".to_owned();
                        } else {
                            text = format_grid_value(
                                project, &column.ty, false, None, value, schema, false,
                            );
                        }
                    } else {
                        text = format_grid_value(
                            project, &column.ty, false, None, value, schema, false,
                        );
                    }
                    if let Some(message) =
                        out_of_range_warning(field, value, presentation.int_bounds())
                    {
                        warning = Some(message);
                        error = true;
                    }
                }
            } else if column.reference {
                let label = column
                    .ref_table
                    .as_deref()
                    .and_then(|table| label_cache.label_for_value(table, Some(row)));
                let cell = grid_ref_cell(
                    project,
                    column.ref_table.as_deref(),
                    Some(row),
                    column.quest_behavior,
                    thumbs,
                    label,
                );
                text = cell.text;
                icon_key = cell.icon_key;
                image = cell.image;
                error = cell.error;
            } else if column.field.is_none() {
                text =
                    format_grid_value(project, &column.ty, false, None, Some(row), schema, false);
            } else {
                text = String::new();
            }
            row_text.push(text);
            row_icons.push(icon_key);
            row_images.push(image);
            row_errors.push(error);
            row_warnings.push(warning);
        }
        if let Some(issue) = &drop_issue {
            let has_range_warning = row_warnings.iter().any(Option::is_some);
            for (col, warning) in row_warnings.iter_mut().enumerate() {
                if !has_range_warning && warning.is_none() {
                    *warning = Some(issue.clone());
                }
                row_errors[col] = true;
            }
        }
        cells.push(row_text);
        icons.push(row_icons);
        images.push(row_images);
        errors.push(row_errors);
        warnings.push(row_warnings);
    }
    // Size columns to fit the header caption and the widest cell (with a
    // reasonable cap); narrower grids get a horizontal scroll bar instead of
    // clipped captions. Columns whose width the user set stay untouched.
    let user_widths = grid.user_widths.borrow();
    for (col, spec) in grid.columns.iter().enumerate() {
        if user_widths.contains(&grid_column_key(&grid.path, spec)) {
            continue;
        }
        let header_width = ui.text_size(&spec.label, false).width + 18;
        let cell_width = cells
            .iter()
            .filter_map(|row| row.get(col))
            .map(|text| ui.text_size(text, false).width + 18)
            .max()
            .unwrap_or(0);
        let icon_width = if icons
            .iter()
            .any(|row| row.get(col).is_some_and(|icon| icon.is_some()))
        {
            20
        } else {
            0
        };
        let mut width = header_width.max(cell_width + icon_width);
        if spec.reference {
            width = width.max(110);
        }
        let width = width.clamp(48, 360);
        if ui[grid.grid]
            .columns()
            .get(col)
            .is_none_or(|column| column.width() != width)
        {
            ui[grid.grid].set_column_width(col, width);
        }
    }
    ui[grid.grid].set_cells(cells);
    for (row, row_images) in images.iter().enumerate() {
        for (col, image) in row_images.iter().enumerate() {
            if let Some(image) = image {
                ui[grid.grid].set_cell_image(row, col, Some(image.clone()));
            }
        }
    }
    for (row, row_errors) in errors.iter().enumerate() {
        for (col, error) in row_errors.iter().enumerate() {
            ui[grid.grid].set_cell_color(
                row,
                col,
                if *error {
                    Some(TextColor::Role(ColorRole::ErrorText))
                } else {
                    None
                },
            );
        }
    }
    for (row, row_warnings) in warnings.iter().enumerate() {
        for (col, warning) in row_warnings.iter().enumerate() {
            if let Some(warning) = warning {
                ui[grid.grid].set_cell_hint(row, col, Some(warning.clone()));
            }
        }
    }
    *grid.cell_icons.borrow_mut() = icons;
    let cell_errors = grid.errors.borrow().clone();
    for (&(row, col), error) in &cell_errors {
        if row < ui[grid.grid].rows() && col < grid.columns.len() {
            ui[grid.grid].set_text(row, col, error.text.clone());
            ui[grid.grid].set_cell_color(row, col, Some(TextColor::Role(ColorRole::ErrorText)));
            ui[grid.grid].set_cell_hint(row, col, Some(error.message.clone()));
        }
    }
    let selected = ui[grid.grid]
        .caret()
        .or_else(|| ui[grid.grid].selection().map(|((row, col), _)| (row, col)));
    let hint = selected
        .and_then(|cell| cell_errors.get(&cell).map(|error| error.message.clone()))
        .or_else(|| {
            selected.and_then(|(row, col)| {
                warnings
                    .get(row)
                    .and_then(|row| row.get(col))
                    .and_then(|warning| warning.clone())
            })
        })
        .or_else(|| {
            warnings
                .iter()
                .flatten()
                .find_map(|warning| warning.clone())
        })
        .unwrap_or_default();
    if ui[grid.grid].hint() != hint {
        ui[grid.grid].set_hint(hint);
    }

    if let Some(summary) = grid.summary
        && let Some(rate_field) = drop_rate_field(&grid.item_fields)
    {
        let total: i64 = rows
            .iter()
            .filter_map(|row| match row {
                Value::Struct(record) => match record.get(&rate_field.name) {
                    Some(Value::Int(rate)) => Some(*rate),
                    _ => None,
                },
                _ => None,
            })
            .sum();
        let percent = drops::format_percent(total);
        let mut caption = format!("Total drop chance: {percent}");
        if let Some(result) = &simulation {
            caption.push_str(&format!(
                " \u{00b7} Nothing: {:.2}% ({} kills)",
                result.nothing_percent(),
                format_thousands(result.kills)
            ));
        }
        ui[summary].set_caption(caption);
        ui[summary].set_text_color(Some(TextColor::Role(ColorRole::GrayText)));
    }
}

struct GridRefCell {
    text: String,
    icon_key: Option<ThumbKey>,
    image: Option<bevel::Image>,
    error: bool,
}

fn grid_ref_cell(
    project: &Project,
    table: Option<&str>,
    value: Option<&Value>,
    quest_behavior: bool,
    thumbs: Option<&ThumbService>,
    label: Option<String>,
) -> GridRefCell {
    let fallback = eostudio::table_icons::table_icon_in(Some(project), table.unwrap_or(""));
    let value = value.cloned().unwrap_or(Value::Ref(RefValue::None));
    let mut icon_key = None;
    let mut has_record = false;
    let (text, error) = match &value {
        Value::Ref(RefValue::Key(key)) => match table {
            Some(table) => {
                if let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
                {
                    has_record = true;
                    icon_key = record_icon(project, table, record).map(|mut icon| {
                        icon.size = eostudio::thumbs::ThumbSize::Small16;
                        icon
                    });
                    (
                        label.unwrap_or_else(|| record_display_name(project, table, key)),
                        false,
                    )
                } else if (table == "maps" || table == "quests")
                    && record_exists(project, table, key)
                {
                    has_record = true;
                    (
                        label.unwrap_or_else(|| record_display_name(project, table, key)),
                        false,
                    )
                } else {
                    ("missing reference".to_owned(), true)
                }
            }
            None => ("missing reference".to_owned(), true),
        },
        Value::Ref(RefValue::Dangling(id)) => {
            if quest_behavior {
                (format!("{id} (no quest with this number)"), false)
            } else {
                (format!("missing (number {id})"), true)
            }
        }
        Value::Ref(RefValue::None) | Value::Int(0) => ("(none)".to_owned(), false),
        Value::Int(number) => {
            if let Some(table) = table
                && let Ok(id) = u32::try_from(*number)
                && let Some(key) = project.lock.table(table).and_then(|lock| lock.key_of(id))
                && let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
            {
                has_record = true;
                icon_key = record_icon(project, table, record).map(|mut icon| {
                    icon.size = eostudio::thumbs::ThumbSize::Small16;
                    icon
                });
                (
                    label.unwrap_or_else(|| record_display_name(project, table, key)),
                    false,
                )
            } else {
                (format!("id {number}"), true)
            }
        }
        _ => ("(none)".to_owned(), false),
    };
    let image = if has_record {
        match (&icon_key, thumbs) {
            (Some(key), Some(service)) => Some(
                service
                    .request(key.clone())
                    .unwrap_or_else(|| fallback.clone()),
            ),
            _ => Some(fallback),
        }
    } else {
        None
    };
    GridRefCell {
        text,
        icon_key,
        image,
        error,
    }
}

fn nested_list_summary_text(
    project: &Project,
    row: &Value,
    field: &str,
    reference_field: &str,
    amount_field: Option<&str>,
    target_table: &str,
) -> String {
    let Value::Struct(record) = row else {
        return String::new();
    };
    let Some(Value::List(items)) = record.get(field) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for item in items {
        let Value::Struct(entry) = item else {
            continue;
        };
        let amount = amount_field.and_then(|name| match entry.get(name) {
            Some(Value::Int(amount)) => Some(*amount),
            _ => None,
        });
        if amount == Some(0) {
            continue;
        }
        let name = match entry.get(reference_field) {
            Some(Value::Ref(RefValue::Key(key))) => {
                if record_exists(project, target_table, key) {
                    record_display_name(project, target_table, key)
                } else {
                    "missing reference".to_owned()
                }
            }
            Some(Value::Ref(RefValue::None)) | Some(Value::Int(0)) | None => continue,
            Some(Value::Int(id)) => u32::try_from(*id)
                .ok()
                .and_then(|id| {
                    project
                        .lock
                        .table(target_table)
                        .and_then(|lock| lock.key_of(id))
                        .cloned()
                })
                .map(|key| record_display_name(project, target_table, &key))
                .unwrap_or_else(|| format!("id {id}")),
            _ => continue,
        };
        match amount {
            Some(amount) if amount > 0 => parts.push(format!("{amount}x {name}")),
            _ => parts.push(name),
        }
    }
    if parts.is_empty() {
        "(none)".to_owned()
    } else {
        parts.join(", ")
    }
}

fn stat_requirements_summary(row: &Value, item_fields: &[Field]) -> String {
    use eostudio_core::schema::Stat;
    let Value::Struct(record) = row else {
        return String::new();
    };
    let mut parts = Vec::new();
    for stat in [
        Stat::Str,
        Stat::Intl,
        Stat::Wis,
        Stat::Agi,
        Stat::Con,
        Stat::Cha,
    ] {
        let Some(field) = item_fields
            .iter()
            .find(|field| field.role(&Role::Stat(stat)))
        else {
            continue;
        };
        let value = match record.get(&field.name) {
            Some(Value::Int(value)) if *value > 0 => *value,
            _ => continue,
        };
        let label = field_label(field);
        let short = label.split_whitespace().next().unwrap_or(label.as_str());
        parts.push(format!("{short} {value}"));
    }
    if parts.is_empty() {
        "\u{2014}".to_owned()
    } else {
        parts.join(", ")
    }
}

fn ref_list_count(row: &Value, field: &str) -> usize {
    let Value::Struct(record) = row else {
        return 0;
    };
    let Some(Value::List(items)) = record.get(field) else {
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

/// Canonical stored value for one fixed reference-list slot id.
fn ref_value_for_id(project: &Project, table: &str, id: i64) -> Value {
    if id <= 0 {
        return Value::Ref(RefValue::None);
    }
    let Ok(id) = u32::try_from(id) else {
        return Value::Int(id);
    };
    match project.lock.table(table).and_then(|lock| lock.key_of(id)) {
        Some(key) => Value::Ref(RefValue::Key(key.clone())),
        None => Value::Ref(RefValue::Dangling(id)),
    }
}

/// Numeric id shown by the fixed reference-list dialog for one stored slot.
fn ref_list_value_id(project: &Project, table: &str, value: &Value) -> i64 {
    match value {
        Value::Int(number) => *number,
        Value::Ref(RefValue::Key(key)) => project
            .lock
            .table(table)
            .and_then(|lock| lock.id_of(key))
            .map(i64::from)
            .unwrap_or(0),
        Value::Ref(RefValue::Dangling(id)) => i64::from(*id),
        Value::Ref(RefValue::None) => 0,
        _ => 0,
    }
}

fn ref_list_count_at(record: &Record, field: &str) -> usize {
    let Some(Value::List(items)) = record.get(field) else {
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

pub(crate) fn format_grid_value(
    project: &Project,
    ty: &FieldType,
    reference: bool,
    target_table: Option<&str>,
    value: Option<&Value>,
    schema: Option<&Schema>,
    quest_behavior: bool,
) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if reference {
        return format_ref_value(project, target_table, value, quest_behavior).0;
    }
    match (ty, value) {
        (FieldType::Int { .. }, Value::Int(number)) => number.to_string(),
        (FieldType::String { .. }, Value::Str(text)) => text.clone(),
        (FieldType::Bool, Value::Bool(checked)) => {
            if *checked {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        (FieldType::Enum { name }, Value::Enum(variant)) => {
            let known = schema
                .and_then(|schema| schema.enum_def(name))
                .is_some_and(|definition| definition.value(variant).is_some());
            if known {
                schema
                    .map(|schema| crate::display::enum_label(schema, name, variant))
                    .unwrap_or_else(|| variant.clone())
            } else {
                format!("Unknown ({})", crate::display::humanize_slug(variant))
            }
        }
        (FieldType::Enum { .. }, Value::Int(number)) => format!("Unknown ({number})"),
        (FieldType::List { .. }, Value::List(items)) => format!("{} item(s)", items.len()),
        (FieldType::Struct(_), Value::Struct(_)) => "{\u{2026}}".to_owned(),
        (_, Value::Enum(variant)) => variant.clone(),
        (_, Value::Int(number)) => number.to_string(),
        (_, Value::Str(text)) => text.clone(),
        (_, Value::Bool(checked)) => {
            if *checked {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        _ => String::new(),
    }
}

pub(crate) fn format_ref_value(
    project: &Project,
    table: Option<&str>,
    value: &Value,
    quest_behavior: bool,
) -> (String, bool, bool) {
    match value {
        Value::Ref(RefValue::None) => ("(none)".to_owned(), false, false),
        Value::Ref(RefValue::Dangling(id)) => {
            if quest_behavior {
                (format!("{id} (no quest with this number)"), false, false)
            } else {
                (format!("missing (number {id})"), true, false)
            }
        }
        Value::Ref(RefValue::Key(key)) => {
            let Some(table) = table else {
                return ("missing reference".to_owned(), true, false);
            };
            if record_exists(project, table, key) {
                (record_display_name(project, table, key), false, true)
            } else {
                ("missing reference".to_owned(), true, false)
            }
        }
        Value::Int(0) => ("(none)".to_owned(), false, false),
        Value::Int(number) => (format!("id {number}"), false, false),
        _ => ("(none)".to_owned(), false, false),
    }
}

fn record_exists(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.map_documents.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    crate::display::record_name(project, table, key)
}

fn ref_list_options(project: &Project, table: &str) -> Vec<RefListOption> {
    let mut options = vec![RefListOption {
        id: 0,
        key: None,
        name: "(none)".to_owned(),
        icon_key: None,
    }];
    let Some(records) = project.tables.get(table) else {
        return options;
    };
    let mut rows: Vec<(u32, Key)> = if let Some(lock) = project.lock.table(table) {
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
        let icon_key = record_icon(project, table, record).map(|mut icon| {
            icon.size = ThumbSize::Small16;
            icon
        });
        options.push(RefListOption {
            id: i64::from(id),
            key: Some(key.clone()),
            name: record_display_name(project, table, &key),
            icon_key,
        });
    }
    options
}

fn ref_list_image(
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
pub(crate) fn open_ref_list_modal(
    ui: &mut Ui<Msg>,
    owner: FormId,
    editor: &mut RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
    doc: &DocKey,
    list_path: &FieldPath,
    field_name: &str,
    row: usize,
) -> bool {
    if editor.ref_list_modal.is_some() {
        return false;
    }
    let Some(detail) = editor.master_details.get(list_path) else {
        return false;
    };
    let Some(list_ui) = detail
        .detail_lists
        .iter()
        .find(|list| list.field.name == field_name)
    else {
        return false;
    };
    if row == usize::MAX || row >= row_count(project, &editor.target, list_path) {
        return false;
    }
    let Some((slots, table)) = fixed_ref_list(&list_ui.field) else {
        return false;
    };
    let field = list_ui.field.clone();
    let target = editor.target.clone();
    let path = FieldPath::new(format!("{}[{row}].{field_name}", list_path.as_str()));
    let mut draft = vec![0i64; slots];
    if let Ok(Value::List(values)) = edit::value_at_editor(project, &target, &path) {
        for (slot, value) in values.iter().take(slots).enumerate() {
            draft[slot] = ref_list_value_id(project, &table, value);
        }
    }
    let entries = ref_list_options(project, &table);
    let fallback = eostudio::table_icons::table_icon_in(Some(project), &table);
    let mut list_images = ImageList::new(16, 16);
    let _ = list_images.add(&fallback);
    let mut image_indices: HashMap<ThumbKey, usize> = HashMap::new();
    for option in &entries {
        if let Some(key) = &option.icon_key
            && !image_indices.contains_key(key)
        {
            let image = ref_list_image(Some(key), thumbs, &fallback);
            let index = list_images.add(&image);
            image_indices.insert(key.clone(), index);
        }
    }

    let (chrome_w, chrome_h) = dialog_chrome(ui);
    let dialog_width = 560;
    let record_count = entries.iter().filter(|entry| entry.id != 0).count();
    let visible_rows = record_count.clamp(4, 12) as i32;
    let list_height = 24 + visible_rows * 18;
    let fixed_height = 14 + 16 + 8 + 21 + 6 + list_height + 6 + 34 + 6 + 23 + 12;
    let dialog_height = fixed_height + chrome_h;
    let client_width = dialog_width - chrome_w;
    let client_height = dialog_height - chrome_h;
    let mut form = ui
        .form()
        .caption(field_label(&field))
        .client_size(client_width, client_height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result({
            let doc = doc.clone();
            move |result| {
                Msg::Editor(EditorMsg::RefListResult {
                    doc: doc.clone(),
                    result,
                })
            }
        });
    let form_id = form.id();
    let target_title = crate::display::table_title_in(Some(project), &table);
    let target_title_lower = target_title.to_lowercase();
    let target_singular = crate::display::table_singular_title_in(Some(project), &table);
    form.add(
        Label::new(format!(
            "Choose up to {slots} {} a character must already know.",
            target_title_lower
        ))
        .show_accel_char(false)
        .bounds(16, 14, client_width - 32, 16),
    );
    form.add(
        Label::new("Find:")
            .show_accel_char(false)
            .bounds(16, 40, 36, 14),
    );
    let filter = form.add(
        Edit::new("")
            .with_accessible_name(format!("Filter {target_title_lower}"))
            .with_placeholder(format!("Filter {target_title_lower}\u{2026}"))
            .bounds(54, 36, client_width - 70, 21)
            .on_change({
                let doc = doc.clone();
                move |text| {
                    Msg::Editor(EditorMsg::RefListFilter {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let list_width = client_width - 32;
    let list = form.add(
        ListView::new()
            .with_accessible_name(target_title.clone())
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .show_header(true)
            .with_images(list_images.clone())
            .column(Column::new(target_singular).with_width(list_width - 24))
            .bounds(16, 64, list_width, list_height)
            .on_toggle({
                let doc = doc.clone();
                move |row, checked| {
                    Msg::Editor(EditorMsg::RefListToggle {
                        doc: doc.clone(),
                        row,
                        checked,
                    })
                }
            }),
    );
    let chosen_label = form.add(
        Label::new("Chosen (0 of 4): none")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(16, 70 + list_height, client_width - 32, 34),
    );
    let buttons_y = client_height - 12 - 23;
    let clear_button = form.add(
        Button::new("Clear Chosen")
            .enabled(false)
            .bounds(16, buttons_y, 100, 23)
            .on_click(Msg::Editor(EditorMsg::RefListClear { doc: doc.clone() })),
    );
    let cancel_x = client_width - 16 - 80;
    let ok_x = cancel_x - 8 - 80;
    form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(ok_x, buttons_y, 80, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(cancel_x, buttons_y, 80, 23),
    );
    let mut modal = RefListModal {
        form: form_id,
        filter,
        list,
        chosen_label,
        clear_button,
        draft,
        entries,
        list_images,
        image_indices,
        rows: Vec::new(),
        filter_text: String::new(),
        slots,
        list_path: list_path.clone(),
        field_name: field_name.to_owned(),
        row,
        table,
    };
    rebuild_ref_list_rows(ui, &mut modal);
    editor.ref_list_modal = Some(modal);
    true
}

fn rebuild_ref_list_rows(ui: &mut Ui<Msg>, modal: &mut RefListModal) {
    let filter = modal.filter_text.trim().to_lowercase();
    modal.rows = modal
        .entries
        .iter()
        .enumerate()
        .filter(|(_, option)| option.id != 0)
        .filter(|(_, option)| filter.is_empty() || option.name.to_lowercase().contains(&filter))
        .map(|(index, _)| index)
        .collect();
    let items: Vec<ListItem> = modal
        .rows
        .iter()
        .map(|&entry_index| {
            let option = &modal.entries[entry_index];
            let checked = modal.draft.contains(&option.id);
            let image = option
                .icon_key
                .as_ref()
                .and_then(|key| modal.image_indices.get(key))
                .copied()
                .unwrap_or(0);
            ListItem::new(option.name.clone())
                .checked(checked)
                .image(image)
        })
        .collect();
    let list = modal.list;
    ui[list].set_images(modal.list_images.clone());
    ui[list].set_items(items);
    let chosen: Vec<String> = modal
        .draft
        .iter()
        .filter(|id| **id != 0)
        .map(|id| {
            modal
                .entries
                .iter()
                .find(|option| option.id == *id)
                .map(|option| option.name.clone())
                .unwrap_or_else(|| "Missing entry".to_owned())
        })
        .collect();
    let count = chosen.len();
    let names = if chosen.is_empty() {
        "none".to_owned()
    } else {
        chosen.join(", ")
    };
    let chosen_label = modal.chosen_label;
    ui[chosen_label].set_caption(format!("Chosen ({count} of {}): {names}", modal.slots));
    let clear = modal.clear_button;
    ui[clear].set_enabled(count > 0);
}

fn row_count(project: &Project, target: &RecordRef, list_path: &FieldPath) -> usize {
    match edit::value_at_editor(project, target, list_path) {
        Ok(Value::List(rows)) => rows.len(),
        _ => 0,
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

pub(crate) fn filter_ref_list(ui: &mut Ui<Msg>, editor: &mut RecordEditor, text: String) {
    let Some(modal) = editor.ref_list_modal.as_mut() else {
        return;
    };
    if modal.filter_text == text {
        return;
    }
    modal.filter_text = text;
    rebuild_ref_list_rows(ui, modal);
}

pub(crate) fn toggle_ref_list(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    row: usize,
    checked: bool,
) -> Result<(), String> {
    let Some(modal) = editor.ref_list_modal.as_mut() else {
        return Ok(());
    };
    let Some(&entry_index) = modal.rows.get(row) else {
        return Ok(());
    };
    let option = modal.entries[entry_index].clone();
    if checked {
        if !modal.draft.contains(&option.id) {
            if let Some(slot) = modal.draft.iter().position(|id| *id == 0) {
                modal.draft[slot] = option.id;
            } else {
                rebuild_ref_list_rows(ui, modal);
                return Err(format!(
                    "Choose up to {} spells. Clear one first.",
                    modal.slots
                ));
            }
        }
    } else {
        for id in &mut modal.draft {
            if *id == option.id {
                *id = 0;
            }
        }
    }
    rebuild_ref_list_rows(ui, modal);
    Ok(())
}

pub(crate) fn clear_ref_list(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    let Some(modal) = editor.ref_list_modal.as_mut() else {
        return;
    };
    modal.draft.fill(0);
    rebuild_ref_list_rows(ui, modal);
}

pub(crate) fn finish_ref_list_modal(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    project: &Project,
    result: ModalResult,
) -> Option<(Command, FieldPath)> {
    let modal = editor.ref_list_modal.take()?;
    ui.close(modal.form);
    if result != ModalResult::Ok {
        return None;
    }
    let target = editor.target.clone();
    let list_path = modal.list_path.clone();
    let mut commands = Vec::new();
    for (slot, new_value) in modal.draft.iter().enumerate() {
        let path = FieldPath::new(format!(
            "{}[{}].{}[{slot}]",
            list_path.as_str(),
            modal.row,
            modal.field_name
        ));
        let old = match edit::value_at_editor(project, &target, &path) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let new = ref_value_for_id(project, &modal.table, *new_value);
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
        return None;
    }
    let command = if commands.len() == 1 {
        commands.pop().expect("one command")
    } else {
        Command::Composite(commands)
    };
    Some((command, list_path))
}

/// Updates the open reference-list modal's icon when a thumbnail arrives.
pub(crate) fn apply_master_detail_thumb_ready(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    key: &ThumbKey,
    image: &Image,
) {
    let Some(modal) = editor.ref_list_modal.as_mut() else {
        return;
    };
    if !modal
        .entries
        .iter()
        .any(|option| option.icon_key.as_ref() == Some(key))
    {
        return;
    }
    if !modal.image_indices.contains_key(key) {
        let index = modal.list_images.push(image.clone());
        modal.image_indices.insert(key.clone(), index);
    }
    rebuild_ref_list_rows(ui, modal);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::index::MapSite;
    use eostudio_core::keys::Key;
    use eostudio_core::map_model::{MapDocument, entity_record, set_map_name, set_map_size};
    use eostudio_core::project::{QuestDialect, QuestSource, blank_record};

    fn key(name: &str) -> Key {
        Key::new(name).expect("valid key")
    }

    fn named_record(project: &Project, table: &str, name: &str) -> Record {
        let schema = project.schema(table).expect("schema");
        let mut record = blank_record(schema);
        record.insert("name".to_owned(), Value::Str(name.to_owned()));
        record
    }

    fn test_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Format").expect("preset");
        let npc = named_record(&project, "npcs", "Christmas Doll");
        project.insert_record("npcs", key("christmas_doll"), npc);
        let item = named_record(&project, "items", "Bow");
        project.insert_record("items", key("bow"), item);
        let shop = named_record(&project, "shops", "Smith");
        project.insert_record("shops", key("smith"), shop);
        let map_schema = project.map_schema().expect("maps schema").clone();
        let mut aeven = MapDocument::empty(&map_schema);
        set_map_name(&mut aeven, &map_schema, "Aeven");
        set_map_size(&mut aeven, &map_schema, 10, 10);
        aeven
            .entity_layers
            .get_mut("spawns")
            .expect("spawns")
            .push(entity_record(
                &map_schema,
                "spawns",
                &[
                    ("x", Value::Int(12)),
                    ("y", Value::Int(40)),
                    ("npc", Value::Ref(RefValue::None)),
                ],
            ));
        aeven
            .entity_layers
            .get_mut("chests")
            .expect("chests")
            .push(entity_record(
                &map_schema,
                "chests",
                &[
                    ("x", Value::Int(7)),
                    ("y", Value::Int(9)),
                    ("item", Value::Ref(RefValue::None)),
                ],
            ));
        let mut to = Record::new();
        to.insert("map".into(), Value::Ref(RefValue::None));
        to.insert("x".into(), Value::Int(0));
        to.insert("y".into(), Value::Int(0));
        aeven
            .entity_layers
            .get_mut("warps")
            .expect("warps")
            .push(entity_record(
                &map_schema,
                "warps",
                &[
                    ("x", Value::Int(12)),
                    ("y", Value::Int(3)),
                    ("to", Value::Struct(to)),
                ],
            ));
        project.insert_map_document(key("aeven"), aeven);
        project.insert_quest(
            key("tutorial"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: String::new(),
            },
        );
        project
    }

    fn layout_test_field(name: &str, group: &str, tab: Option<&str>) -> Field {
        Field {
            name: name.to_owned(),
            ty: FieldType::Int { min: 0, max: 252 },
            reserved: false,
            roles: Vec::new(),
            reference: None,
            element_reference: None,
            hints: eostudio_core::schema::EditorHints {
                label: Some(name.to_owned()),
                group: Some(group.to_owned()),
                tab: tab.map(str::to_owned),
                ..Default::default()
            },
            default: None,
            span: None,
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct LayoutPage {
        caption: String,
        sections: Vec<(String, Vec<String>)>,
    }

    #[derive(Clone, Copy)]
    enum LayoutMode {
        Legacy,
        Current,
    }

    fn layout_signature(schema: &Schema, mode: LayoutMode) -> Vec<LayoutPage> {
        let ordered = ordered_fields(schema);
        let attached = schema.attach_to.is_some();
        let legacy_scalar = |field: &Field| {
            explicit_tab(field)
                .map(str::to_owned)
                .unwrap_or_else(|| "General".to_owned())
        };
        let legacy_list = |field: &Field| {
            explicit_tab(field)
                .map(str::to_owned)
                .or_else(|| field.hints.group.clone().filter(|group| !group.is_empty()))
                .unwrap_or_else(|| field_label(field))
        };
        let scalar_caption = |field: &Field| match mode {
            LayoutMode::Legacy => legacy_scalar(field),
            LayoutMode::Current => scalar_tab_caption(field, &ordered, attached),
        };
        let list_caption = |field: &Field| match mode {
            LayoutMode::Legacy => legacy_list(field),
            LayoutMode::Current => field_tab_caption(field, &ordered, attached),
        };
        let mut pages: Vec<String> = Vec::new();
        for field in &ordered {
            if hidden_field(field, attached) || tab_is_header(field) {
                continue;
            }
            if matches!(field.ty, FieldType::List { .. }) {
                if has_master_detail_widget(field) {
                    pages.push(list_caption(field));
                }
            } else {
                let caption = scalar_caption(field);
                if !pages.contains(&caption) {
                    pages.push(caption);
                }
            }
        }
        for field in &ordered {
            if hidden_field(field, attached) || tab_is_header(field) {
                continue;
            }
            if matches!(field.ty, FieldType::List { .. }) && !has_master_detail_widget(field) {
                let caption = list_caption(field);
                if !pages.contains(&caption) {
                    pages.push(caption);
                }
            }
        }
        let table_no_tabs = pages.len() <= 1;
        let mut scalar_pages: Vec<LayoutPage> = Vec::new();
        let mut list_pages: Vec<LayoutPage> = Vec::new();
        let ensure_page = |pages: &mut Vec<LayoutPage>, caption: String| {
            if !pages.iter().any(|page| page.caption == caption) {
                pages.push(LayoutPage {
                    caption,
                    sections: Vec::new(),
                });
            }
        };
        let add_section = |page: &mut LayoutPage, section: &str, field: &Field| {
            if let Some((_, fields)) = page
                .sections
                .iter_mut()
                .find(|(caption, _)| caption == section)
            {
                fields.push(field.name.clone());
            } else {
                page.sections
                    .push((section.to_owned(), vec![field.name.clone()]));
            }
        };
        for field in &ordered {
            if hidden_field(field, attached) || tab_is_header(field) {
                continue;
            }
            if matches!(field.ty, FieldType::List { .. }) {
                let caption = if table_no_tabs {
                    "General".to_owned()
                } else {
                    list_caption(field)
                };
                if has_master_detail_widget(field) {
                    list_pages.push(LayoutPage {
                        caption,
                        sections: Vec::new(),
                    });
                    continue;
                }
                if table_no_tabs || scalar_pages.iter().any(|page| page.caption == caption) {
                    ensure_page(&mut scalar_pages, caption.clone());
                    let page = scalar_pages
                        .iter_mut()
                        .find(|page| page.caption == caption)
                        .expect("ensured page");
                    add_section(page, &field_section_caption(field), field);
                } else {
                    list_pages.push(LayoutPage {
                        caption: caption.clone(),
                        sections: vec![(caption, vec![field.name.clone()])],
                    });
                }
            } else {
                let caption = if table_no_tabs {
                    "General".to_owned()
                } else {
                    scalar_caption(field)
                };
                ensure_page(&mut scalar_pages, caption.clone());
                let page = scalar_pages
                    .iter_mut()
                    .find(|page| page.caption == caption)
                    .expect("ensured page");
                add_section(page, &field_section_caption(field), field);
            }
        }
        scalar_pages.sort_by_key(|page| tab_rank(&schema.table, &page.caption));
        for page in &mut scalar_pages {
            page.sections
                .sort_by_key(|(caption, _)| if caption == "General" { 0 } else { 1 });
        }
        scalar_pages.extend(list_pages);
        scalar_pages
    }

    fn page_for<'a>(pages: &'a [LayoutPage], caption: &str) -> &'a LayoutPage {
        pages
            .iter()
            .find(|page| page.caption == caption)
            .unwrap_or_else(|| panic!("page {caption:?} in {pages:?}"))
    }

    #[test]
    fn group_tab_inference_keeps_builtin_form_layouts_unchanged() {
        for preset in eostudio_core::schema::presets::preset_names() {
            for schema in eostudio_core::schema::presets::load(preset) {
                assert_eq!(
                    layout_signature(&schema, LayoutMode::Legacy),
                    layout_signature(&schema, LayoutMode::Current),
                    "{preset} / {} form layout changed",
                    schema.table
                );
            }
        }
    }

    #[test]
    fn field_without_tab_follows_its_group_tab_and_explicit_tab_wins() {
        let items = eostudio_core::schema::presets::load_table("0.3.x", "items")
            .expect("items preset schema");

        // A new Stats field joins the existing Stats tab and Stats section.
        let mut stats_schema = items.clone();
        stats_schema
            .fields
            .push(layout_test_field("mana_regen", "Stats", None));
        let stats_pages = layout_signature(&stats_schema, LayoutMode::Current);
        let stats_page = page_for(&stats_pages, "Stats");
        assert!(
            stats_page
                .sections
                .iter()
                .any(|(section, fields)| section == "Stats"
                    && fields.contains(&"mana_regen".to_owned())),
            "new Stats field sits on the Stats tab with the other stats: {stats_pages:?}"
        );
        let general_page = page_for(&stats_pages, "General");
        assert!(
            !general_page
                .sections
                .iter()
                .any(|(_, fields)| fields.contains(&"mana_regen".to_owned())),
            "no second Stats section on General: {general_page:?}"
        );

        // A new General field stays on the General tab (header fields do not count).
        let mut general_schema = items.clone();
        general_schema
            .fields
            .push(layout_test_field("mana_bonus", "General", None));
        let general_pages = layout_signature(&general_schema, LayoutMode::Current);
        let general_page = page_for(&general_pages, "General");
        assert!(
            general_page
                .sections
                .iter()
                .any(|(section, fields)| section == "General"
                    && fields.contains(&"mana_bonus".to_owned())),
            "new General field stays on General: {general_pages:?}"
        );

        // A new group has no tab of its own, so it stays on General as before.
        let mut new_group_schema = items.clone();
        new_group_schema
            .fields
            .push(layout_test_field("radiance", "Radiance", None));
        let new_group_pages = layout_signature(&new_group_schema, LayoutMode::Current);
        let general_page = page_for(&new_group_pages, "General");
        assert!(
            general_page
                .sections
                .iter()
                .any(|(section, fields)| section == "Radiance"
                    && fields.contains(&"radiance".to_owned())),
            "new group falls back to General: {new_group_pages:?}"
        );
        assert!(
            !new_group_pages
                .iter()
                .any(|page| page.caption == "Radiance"),
            "new group does not invent a tab: {new_group_pages:?}"
        );

        // A group spread over two tabs uses its most common tab.
        let mut split_schema = items.clone();
        split_schema.fields = vec![
            layout_test_field("alpha_one", "Split", Some("Alpha")),
            layout_test_field("alpha_two", "Split", Some("Alpha")),
            layout_test_field("beta_one", "Split", Some("Beta")),
            layout_test_field("split_extra", "Split", None),
            layout_test_field("explicit_general", "Split", Some("General")),
        ];
        let split_pages = layout_signature(&split_schema, LayoutMode::Current);
        let alpha = page_for(&split_pages, "Alpha");
        assert!(
            alpha
                .sections
                .iter()
                .any(|(_, fields)| fields.contains(&"split_extra".to_owned())),
            "field follows the most common tab of its group: {split_pages:?}"
        );
        let general = page_for(&split_pages, "General");
        assert!(
            general
                .sections
                .iter()
                .any(|(_, fields)| fields.contains(&"explicit_general".to_owned())),
            "an explicit tab always wins: {split_pages:?}"
        );
    }

    #[test]
    fn used_by_formats_attached_record_with_one_based_list_position() {
        let project = test_project();
        let site = RefSite {
            source: Source::Attached {
                owner_table: "npcs".to_owned(),
                owner_key: key("christmas_doll"),
                table: "drops".to_owned(),
                index: 0,
            },
            path: FieldPath::new("drops[0].item_id"),
        };
        assert_eq!(
            format_source_site(&project, &site),
            "Christmas Doll \u{2013} Drop"
        );
    }

    #[test]
    fn used_by_formats_scalar_and_nested_schema_labels() {
        let project = test_project();
        let scalar = RefSite {
            source: Source::Record {
                table: "items".to_owned(),
                key: key("bow"),
            },
            path: FieldPath::new("class_requirement"),
        };
        assert_eq!(
            format_source_site(&project, &scalar),
            "Bow \u{2013} Class requirement"
        );
        let nested = RefSite {
            source: Source::Record {
                table: "shops".to_owned(),
                key: key("smith"),
            },
            path: FieldPath::new("crafts[0].ingredients[2].item_id"),
        };
        assert_eq!(
            format_source_site(&project, &nested),
            "Smith \u{2013} Craft Ingredient"
        );
    }

    #[test]
    fn used_by_formats_map_sites_with_map_name() {
        let project = test_project();
        let spawn = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite {
                    layer: "spawns".to_owned(),
                    index: 0,
                },
            },
            path: FieldPath::new("spawns[0].npc"),
        };
        assert_eq!(
            format_source_site(&project, &spawn),
            "Aeven (12,40) \u{2013} NPC spawn"
        );
        let warp = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite {
                    layer: "warps".to_owned(),
                    index: 0,
                },
            },
            path: FieldPath::new("warps[12,3].to.map"),
        };
        assert_eq!(
            format_source_site(&project, &warp),
            "Aeven (12,3) \u{2013} Warp"
        );
        let chest = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite {
                    layer: "chests".to_owned(),
                    index: 0,
                },
            },
            path: FieldPath::new("chests[0].item"),
        };
        assert_eq!(
            format_source_site(&project, &chest),
            "Aeven (7,9) \u{2013} Chest item"
        );
    }

    #[test]
    fn used_by_shows_quest_name_and_state() {
        let project = test_project();
        let empty = RefSite {
            source: Source::Quest {
                key: key("tutorial"),
            },
            path: FieldPath::new(""),
        };
        assert_eq!(format_source_site(&project, &empty), "Quest Tutorial");
        let path = RefSite {
            source: Source::Quest {
                key: key("tutorial"),
            },
            path: FieldPath::new("Begin"),
        };
        assert_eq!(
            format_source_site(&project, &path),
            "Quest Tutorial (state Begin)"
        );
    }

    #[test]
    fn reveal_delta_scrolls_minimally_to_show_a_widget() {
        let viewport = Rect::new(10, 20, 300, 200);
        let visible = Rect::new(30, 40, 100, 20);
        assert_eq!(reveal_delta(viewport, visible, 8), None);
        let below = Rect::new(30, 230, 100, 20);
        assert_eq!(reveal_delta(viewport, below, 8), Some(Point::new(0, 38)));
        let above = Rect::new(30, 2, 100, 10);
        assert_eq!(reveal_delta(viewport, above, 8), Some(Point::new(0, -26)));
        let right = Rect::new(290, 40, 60, 20);
        assert_eq!(reveal_delta(viewport, right, 8), Some(Point::new(48, 0)));
        let left = Rect::new(0, 40, 20, 20);
        assert_eq!(reveal_delta(viewport, left, 8), Some(Point::new(-18, 0)));
    }

    #[test]
    fn slot_amount_after_item_change_cases() {
        let none = Value::Ref(RefValue::None);
        let a = Value::Ref(RefValue::Key(key("a")));
        let b = Value::Ref(RefValue::Key(key("b")));
        // Empty slot gets amount 1.
        assert_eq!(slot_amount_after_item_change(None, &a, 0, 0, 252), Some(1));
        assert_eq!(
            slot_amount_after_item_change(Some(&none), &a, 0, 0, 252),
            Some(1)
        );
        // An existing positive amount is not overwritten.
        assert_eq!(
            slot_amount_after_item_change(Some(&none), &a, 5, 0, 252),
            None
        );
        // The 1 is clamped to the field's own schema bounds.
        assert_eq!(
            slot_amount_after_item_change(Some(&none), &a, 0, 2, 10),
            Some(2)
        );
        assert_eq!(
            slot_amount_after_item_change(Some(&none), &a, 0, 5, 5),
            Some(5)
        );
        assert_eq!(
            slot_amount_after_item_change(Some(&none), &a, 0, 0, 0),
            None
        );
        // Clearing the item clears the amount.
        assert_eq!(
            slot_amount_after_item_change(Some(&a), &none, 5, 0, 252),
            Some(0)
        );
        assert_eq!(
            slot_amount_after_item_change(Some(&a), &none, 0, 0, 252),
            None
        );
        // Replacing a filled slot keeps its amount.
        assert_eq!(slot_amount_after_item_change(Some(&a), &b, 3, 0, 252), None);
    }

    #[test]
    fn grid_ref_cell_marks_missing_and_dangling_references() {
        let project = test_project();
        let none = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::None)),
            false,
            None,
            None,
        );
        assert_eq!(none.text, "(none)");
        assert!(none.image.is_none(), "an empty reference has no icon");
        let zero = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Int(0)),
            false,
            None,
            None,
        );
        assert_eq!(zero.text, "(none)");
        assert!(zero.image.is_none(), "a zero reference id has no icon");
        let bow = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Key(key("bow")))),
            false,
            None,
            None,
        );
        assert_eq!(bow.text, "Bow");
        assert!(bow.image.is_some(), "a real reference keeps its icon");
        let missing = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Key(key("ghost")))),
            false,
            None,
            None,
        );
        assert_eq!(missing.text, "missing reference");
        assert!(missing.error, "missing reference cells use the error color");
        let dangling = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Dangling(42))),
            false,
            None,
            None,
        );
        assert_eq!(dangling.text, "missing (number 42)");
        assert!(
            dangling.error,
            "dangling reference cells use the error color"
        );
    }

    #[test]
    fn fixed_ref_list_preset_schema_and_stored_ids_round_trip() {
        for preset in ["0.0.28", "0.3.x"] {
            let mut project = Project::from_preset(preset, "Preset").expect("preset");
            let schema = project
                .schema("skill_masters")
                .expect("skill_masters")
                .clone();
            let skills = schema.field("skills").expect("skills");
            let FieldType::List { item, .. } = &skills.ty else {
                panic!("{preset}: skills is a list");
            };
            let FieldType::Struct(fields) = item.as_ref() else {
                panic!("{preset}: skills items are structs");
            };
            let requirements = fields
                .iter()
                .find(|field| field.name == "skill_requirements")
                .expect("skill_requirements field");
            assert_eq!(
                fixed_ref_list(requirements),
                Some((4, "spells".to_owned())),
                "{preset}: skills store four required spell ids"
            );
            let spell_keys: Vec<Key> = ["heal", "ward", "fire", "ice"]
                .iter()
                .map(|name| key(name))
                .collect();
            project.lock.assign("spells", &spell_keys);
            for (index, name) in ["Heal", "Ward", "Fire", "Ice"].iter().enumerate() {
                let record = named_record(&project, "spells", name);
                project.insert_record("spells", spell_keys[index].clone(), record);
            }
            assert_eq!(
                ref_list_value_id(&project, "spells", &Value::Int(2)),
                2,
                "{preset}: numeric required spell id"
            );
            assert_eq!(
                ref_list_value_id(
                    &project,
                    "spells",
                    &Value::Ref(RefValue::Key(spell_keys[1].clone()))
                ),
                2,
                "{preset}: resolved key maps to its locked spell id"
            );
            assert_eq!(
                ref_list_value_id(&project, "spells", &Value::Ref(RefValue::Dangling(9))),
                9,
                "{preset}: dangling required spell id is preserved"
            );
            assert_eq!(
                ref_list_value_id(&project, "spells", &Value::Ref(RefValue::None)),
                0,
                "{preset}: empty required spell slot"
            );
            let options = ref_list_options(&project, "spells");
            assert_eq!(options.len(), 5, "{preset}: none plus four spells");
            assert_eq!(options[2].id, 2);
            assert_eq!(options[2].name, "Ward");
        }
    }

    #[test]
    fn drop_rate_and_talk_rate_hints_are_computed_generically() {
        assert_eq!(
            compute_hint(&HintKind::DropRate, Some(&Value::Int(19_200))).map(|hint| hint.text),
            Some("30.00%".to_owned())
        );
        assert!(
            !compute_hint(&HintKind::DropRate, Some(&Value::Int(70_000)))
                .expect("hint")
                .warn,
            "drop chances above 100% are not warned"
        );
        assert_eq!(
            compute_hint(&HintKind::TalkRate, Some(&Value::Int(50))).map(|hint| hint.text),
            Some("50% chance".to_owned())
        );
        assert!(
            compute_hint(&HintKind::TalkRate, Some(&Value::Int(120))).is_some_and(|hint| hint.warn)
        );
    }
}
