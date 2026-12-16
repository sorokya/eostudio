//! The generated record form (M3 A4, M4.5 F5).
//!
//! A record schema drives a header strip (the preview and the record's name/key
//! identity fields), a tab control with one tab per schema group or list field
//! plus a final "Used by" tab, and a property-grid style help pane at the
//! bottom. Within a tab, scalar fields flow in one or two columns depending on
//! the editor width. Each field gets a widget by value type: spin/text edit for
//! ints, edit with max length for strings, check box for bools, combo for enums,
//! a read-only reference stub with a "Go to" button for refs, and a grid with
//! row buttons for list of structs. Reserved fields are hidden. Attached tables
//! (drops, talk) get their own tabs and "Used by" is always the last tab.
//!
//! Reference cells in list grids are app-driven (`GridEdit::App`): F2, Enter,
//! a double-click, the drop button or Alt+Down opens the shared `RecordPicker`
//! at the cell rectangle, and typing opens it pre-filtered. F12 on a focused
//! reference cell is "Go to definition": it opens the referenced record.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use bevel::{
    Align, Alignment, Anchors, Bevel, Button, Canvas, CheckBox, ColorRole, ComboBox, ComboStyle,
    Edit, Grid, GridColumn, GridEdit, GroupBox, Handle, Label, LinkLabel, PageControl, Panel,
    Point, Rect, ScrollBox, SpinEdit, TabSheet, TextColor, Ui, Widget, WidgetId,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, record_icon};
use eostudio_core::edit::{self, FieldPath, RecordRef};
use eostudio_core::index::{RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Role, Schema};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::preview::{self, RecordPreview};
use crate::editor::ref_field::{self, RefField};
use crate::msg::{EditorMsg, Msg, RefMsg};
use crate::sim_panel::{
    SIM_PANEL_HEIGHT, SimMode, SimPanel, SimPanelOptions, SimState, build_sim_panel, mid_level_npc,
    place_sim_panel, refresh_sim_panel, run_sim_panel, slot_for_item_type,
};
use eostudio_core::combat::{ClassInfo, ItemStats, NpcStats};

pub const GROUP_X: i32 = 8;
pub const GROUP_WIDTH: i32 = 624;
pub const TWO_COLUMN_MIN_WIDTH: i32 = 900;

pub const PREVIEW_HOST_WIDTH: i32 = preview::ITEM_PREVIEW_GROUP_WIDTH + 2 * GROUP_X;
const MIN_RECORD_WIDTH: i32 = 280;
const HEADER_RIGHT_MARGIN: i32 = 8;
const FALLBACK_WIDTH: i32 = 850;
const TAB_CONTENT_WIDTH_DELTA: i32 = 30;
const TAB_MARGIN: i32 = 8;
const TAB_CONTENT_TOP: i32 = 9;
const TAB_BOTTOM: i32 = 4;
const COLUMN_GAP: i32 = 12;
const HEADER_COLUMN_GAP: i32 = 8;
const FIELD_GAP: i32 = 6;
const ROW_HEIGHT: i32 = 28;
const LABEL_WIDTH: i32 = 140;
const INPUT_MAX_WIDTH: i32 = 300;
const MIN_INPUT_WIDTH: i32 = 120;
const UNIT_WIDTH: i32 = 42;
const HINT_WIDTH: i32 = 128;
const BUTTON_WIDTH: i32 = 70;
const BUTTON_GAP: i32 = 8;
const BUTTON_COLUMN: i32 = BUTTON_WIDTH + BUTTON_GAP;
const HELP_PANE_HEIGHT: i32 = 58;
const NESTED_GRID_HEIGHT: i32 = 140;
const HEADER_FIELDS_Y: i32 = 36;
const HEADER_FIELDS_Y_STACKED: i32 = 34;
const HEADER_PAD_BOTTOM: i32 = 12;
const HEADER_PAD_BOTTOM_STACKED: i32 = 8;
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
    Ref {
        field: RefField,
    },
}

/// One column of a generated list grid.
#[derive(Debug, Clone)]
pub struct GridColumnSpec {
    /// The struct field, or `None` for a list of primitives or a computed column.
    pub field: Option<Field>,
    pub label: String,
    pub ty: FieldType,
    pub reference: bool,
    /// A computed, read-only hint column (for example drop chance as a percentage).
    pub computed: Option<ComputedColumn>,
}

/// A generic computed grid column keyed by schema information, never by widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputedColumn {
    /// The percentage chance represented by a schema field with the `drop_rate` role.
    DropRatePercent { field: String },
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
pub struct GridBinding {
    pub grid: Handle<Grid<Msg>>,
    pub path: FieldPath,
    pub schema_table: String,
    pub item_fields: Vec<Field>,
    pub columns: Vec<GridColumnSpec>,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HintKind {
    DropRate,
    TalkRate,
}

#[derive(Debug, Clone)]
struct HintBinding {
    label: Handle<Label>,
    kind: HintKind,
}

#[derive(Debug, Clone)]
struct FieldMeta {
    label: String,
    help: String,
}

#[derive(Debug, Clone)]
struct FieldHint {
    text: String,
    warn: bool,
}

/// One scalar field's layout handles inside a tab or the header.
#[derive(Debug, Clone)]
struct ScalarCell {
    path: FieldPath,
    field: Field,
    label: Handle<Label>,
    unit: Option<Handle<Label>>,
    hint: Option<Handle<Label>>,
    /// The "..." smart graphic picker button for a `graphic:<file>` or
    /// `doll_graphic` field.
    picker: Option<Handle<Button<Msg>>>,
}

/// One nested list (e.g. shop craft ingredients) inside an outer list cell.
#[derive(Debug, Clone)]
struct NestedCell {
    field_name: String,
    label: Handle<Label>,
    explanation: Option<Handle<Label>>,
    grid: Handle<Grid<Msg>>,
    buttons: Vec<Handle<Button<Msg>>>,
    summary: Option<Handle<Label>>,
}

/// One list field's layout handles inside a tab.
#[derive(Debug, Clone)]
struct ListCell {
    path: FieldPath,
    field: Field,
    explanation: Option<Handle<Label>>,
    grid: Handle<Grid<Msg>>,
    buttons: Vec<Handle<Button<Msg>>>,
    summary: Option<Handle<Label>>,
    nested: Vec<NestedCell>,
}

#[derive(Debug, Clone)]
enum TabItem {
    Scalar(ScalarCell),
    List(ListCell),
}

#[derive(Debug, Clone)]
struct TabLayout {
    caption: String,
    description: String,
    sheet: Handle<TabSheet>,
    scroll: Handle<ScrollBox>,
    group: Handle<GroupBox>,
    items: Vec<TabItem>,
    /// Scalar tabs are reused by caption; list tabs are one per list field.
    scalar_tab: bool,
    /// Used by tab content height (links are laid out once).
    fixed_height: Option<i32>,
}

#[derive(Debug, Clone)]
struct HeaderLayout {
    group: Handle<GroupBox>,
    key_label: Handle<Label>,
    cells: Vec<ScalarCell>,
}

/// State for one open record document.
#[derive(Debug, Clone)]
pub struct RecordEditor {
    pub target: RecordRef,
    /// The scrolling box of the active tab (kept for focus/navigation helpers).
    pub scroll: Handle<ScrollBox>,
    #[allow(dead_code)]
    pub root: Handle<Panel>,
    pub pages: Handle<PageControl<Msg>>,
    pub header: Handle<Panel>,
    pub preview_host: Option<Handle<ScrollBox>>,
    pub help_background: Handle<Canvas<Msg>>,
    pub help_title_label: Handle<Label>,
    pub help_body_label: Handle<Label>,
    pub fields: BTreeMap<FieldPath, FieldBinding>,
    /// Field paths in the order their widgets were created (schema order, header first).
    pub field_order: Vec<FieldPath>,
    pub grids: BTreeMap<FieldPath, GridBinding>,
    /// The "..." smart graphic picker button for each `graphic:<file>` or
    /// `doll_graphic` field.
    pub gfx_picker_buttons: BTreeMap<FieldPath, Handle<Button<Msg>>>,
    /// NPC, item or spell preview panel when the table has one.
    pub preview: Option<RecordPreview>,
    /// Combat simulator panel on an NPC's or equipment item's Combat tab.
    pub sim: Option<SimPanel>,
    /// Index of the tab hosting `sim`.
    pub sim_tab: Option<usize>,
    pub active_tab: usize,
    /// The text currently shown in the description pane (exposed for tests).
    pub help_title: RefCell<String>,
    pub help_body: RefCell<String>,
    width: Cell<i32>,
    preview_height: i32,
    header_layout: HeaderLayout,
    tab_layouts: Vec<TabLayout>,
    hints: BTreeMap<FieldPath, HintBinding>,
    field_meta: BTreeMap<FieldPath, FieldMeta>,
    field_tabs: BTreeMap<FieldPath, usize>,
}

#[allow(dead_code)]
impl RecordEditor {
    /// Captions of every tab in order (the last is "Used by (N)").
    pub fn tab_captions(&self) -> Vec<String> {
        self.tab_layouts
            .iter()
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

    /// The scroll box of a named tab, for tests and navigation.
    pub fn tab_scroll(&self, caption: &str) -> Option<Handle<ScrollBox>> {
        self.tab_layouts
            .iter()
            .find(|tab| tab.caption == caption)
            .map(|tab| tab.scroll)
    }

    /// The "Record" group box beside (or under) the preview, for tests.
    pub fn record_group(&self) -> Handle<GroupBox> {
        self.header_layout.group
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
            for (index, item) in tab.items.iter().enumerate() {
                if let TabItem::Scalar(cell) = item {
                    audit_scalar_readability(
                        ui,
                        &format!("{} field {index}", tab.caption),
                        cell,
                        &self.fields,
                        min_input_width,
                        &mut violations,
                    );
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
        if let Some(group_rect) = ui.widget_rect(self.header_layout.group) {
            audit_control(
                ui,
                group_rect,
                margin,
                "Record",
                "key label",
                self.header_layout.key_label,
                &mut violations,
            );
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
        }
        for tab in &self.tab_layouts {
            let Some(group_rect) = ui.widget_rect(tab.group) else {
                continue;
            };
            for (index, item) in tab.items.iter().enumerate() {
                match item {
                    TabItem::Scalar(cell) => audit_scalar_cell(
                        ui,
                        group_rect,
                        margin,
                        &format!("{} field {index}", tab.caption),
                        cell,
                        &self.fields,
                        &mut violations,
                    ),
                    TabItem::List(cell) => audit_list_cell(
                        ui,
                        group_rect,
                        margin,
                        &tab.caption,
                        index,
                        cell,
                        &mut violations,
                    ),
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
    match binding {
        FieldBinding::IntSpin { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, min_input_width);
            }
        }
        FieldBinding::IntEdit { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, min_input_width);
            }
        }
        FieldBinding::Str { widget } => {
            if let Some(rect) = ui.widget_rect(*widget) {
                check_width(&cell.field.name, rect.width, min_input_width);
            }
        }
        FieldBinding::Enum { widget, .. } => {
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
            FieldBinding::Enum { widget, .. } => audit_control(
                ui,
                group,
                margin,
                parent_name,
                &cell.field.name,
                *widget,
                violations,
            ),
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
    if let Some(unit) = cell.unit {
        audit_control(ui, group, margin, parent_name, "unit", unit, violations);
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
    let mut out = String::new();
    for (index, part) in name.split('_').filter(|part| !part.is_empty()).enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if out.is_empty() { name.to_owned() } else { out }
}

fn field_label(field: &Field) -> String {
    field
        .hints
        .label
        .clone()
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| humanize_name(&field.name))
}

fn field_help(field: &Field) -> String {
    field.hints.help.clone().unwrap_or_default()
}

fn field_has_checkbox_widget(field: &Field) -> bool {
    field.hints.widget.as_deref() == Some("checkbox")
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
    field
        .hints
        .tab
        .as_deref()
        .is_some_and(|tab| tab.eq_ignore_ascii_case("Header"))
}

fn scalar_tab_caption(field: &Field) -> String {
    field
        .hints
        .tab
        .clone()
        .filter(|tab| !tab.is_empty())
        .or_else(|| field.hints.group.clone().filter(|group| !group.is_empty()))
        .unwrap_or_else(|| "General".to_owned())
}

fn field_tab_caption(field: &Field) -> String {
    field
        .hints
        .tab
        .clone()
        .filter(|tab| !tab.is_empty())
        .or_else(|| field.hints.group.clone().filter(|group| !group.is_empty()))
        .unwrap_or_else(|| field_label(field))
}

fn tab_rank(table: &str, caption: &str) -> usize {
    let order: &[&str] = match table {
        "items" => &["General", "Stats", "Requirements", "Equipment", "Combat"],
        "npcs" => &["General", "Combat", "Associations", "Drops", "Talk"],
        "spells" => &["General", "Effect", "Combat"],
        "shops" => &["General", "Requirements", "Trades", "Crafts"],
        "skill_masters" => &["General", "Requirements", "Spells"],
        "inns" => &["General", "Spawn", "Sleep", "Alternate spawn", "Questions"],
        "classes" => &["General", "Stats"],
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

fn hint_kind(schema_table: &str, field: &Field) -> Option<HintKind> {
    if field.role(&Role::DropRate) {
        Some(HintKind::DropRate)
    } else if schema_table == "talk" && field.name == "rate" {
        Some(HintKind::TalkRate)
    } else {
        None
    }
}

fn format_drop_percent(rate: i64) -> String {
    format!("{:.2}%", rate as f64 * 100.0 / 64_000.0)
}

fn compute_hint(kind: HintKind, value: Option<&Value>) -> Option<FieldHint> {
    let Some(Value::Int(value)) = value else {
        return None;
    };
    let value = *value;
    match kind {
        HintKind::DropRate => Some(FieldHint {
            text: format_drop_percent(value),
            warn: value > 64_000,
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
    }
}

fn binding_id(binding: &FieldBinding) -> WidgetId {
    match binding {
        FieldBinding::IntSpin { widget } => widget.id(),
        FieldBinding::IntEdit { widget } => widget.id(),
        FieldBinding::Str { widget } => widget.id(),
        FieldBinding::Bool { widget } => widget.id(),
        FieldBinding::Checkbox { widget } => widget.id(),
        FieldBinding::Enum { widget, .. } => widget.id(),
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

fn create_tab(
    ui: &mut Ui<Msg>,
    pages: Handle<PageControl<Msg>>,
    doc_key: &DocKey,
    caption: &str,
    description: String,
    scalar_tab: bool,
) -> TabLayout {
    let sheet = ui.add(pages, TabSheet::new(caption.to_owned()));
    let scroll = ui.add(
        sheet,
        ScrollBox::new().align(Align::Client).bounds(0, 0, 640, 200),
    );
    let group = ui.add(scroll, GroupBox::new("").bounds(0, 0, GROUP_WIDTH, 48));
    let _ = doc_key;
    TabLayout {
        caption: caption.to_owned(),
        description,
        sheet,
        scroll,
        group,
        items: Vec::new(),
        scalar_tab,
        fixed_height: None,
    }
}

fn ensure_scalar_tab(
    ui: &mut Ui<Msg>,
    pages: Handle<PageControl<Msg>>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    caption: &str,
    description: String,
) -> usize {
    if let Some(index) = editor
        .tab_layouts
        .iter()
        .position(|tab| tab.scalar_tab && tab.caption == caption)
    {
        return index;
    }
    let tab = create_tab(ui, pages, doc_key, caption, description, true);
    let index = editor.tab_layouts.len();
    editor.tab_layouts.push(tab);
    index
}

fn bind_field(editor: &mut RecordEditor, path: FieldPath, binding: FieldBinding) {
    if !editor.fields.contains_key(&path) {
        editor.field_order.push(path.clone());
    }
    editor.fields.insert(path, binding);
}

#[allow(clippy::too_many_arguments)]
fn build_scalar_cell(
    ui: &mut Ui<Msg>,
    group: Handle<GroupBox>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    schema: Option<&Schema>,
    schema_table: &str,
    _base_path: &FieldPath,
    path: FieldPath,
    field: &Field,
    record: &Record,
) -> ScalarCell {
    let label_text = format!("{}:", field_label(field));
    let help = field_help(field);
    let unit = field.hints.unit.clone();
    let value = record.get(&field.name);
    let label = ui.add(
        group,
        Label::new(label_text)
            .hint(help.clone())
            .bounds(FIELD_X, 0, INPUT_MAX_WIDTH, 14),
    );

    let mut unit_label = None;
    let mut picker = None;
    match (&field.ty, field.reference.is_some()) {
        (FieldType::Int { .. }, true) => {
            let field_widget = ref_field::build_ref_field(
                ui,
                group,
                doc_key,
                &path,
                0,
                0,
                INPUT_MAX_WIDTH,
                help.clone(),
            );
            if let Some(unit) = &unit {
                let widget = ui.add(
                    group,
                    Label::new(unit.as_str()).bounds(0, 0, UNIT_WIDTH, 14),
                );
                unit_label = Some(widget);
            }
            bind_field(
                editor,
                path.clone(),
                FieldBinding::Ref {
                    field: field_widget,
                },
            );
        }
        (FieldType::Int { min, max }, false) => {
            let number = match value {
                Some(Value::Int(number)) => *number,
                Some(Value::Bool(flag)) => i64::from(*flag),
                _ => 0,
            };
            if field_has_checkbox_widget(field) {
                let widget = CheckBox::new("")
                    .checked(number != 0)
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Editor(EditorMsg::Int {
                                doc: doc.clone(),
                                path: path.clone(),
                                value: i64::from(value),
                            })
                        }
                    })
                    .bounds(0, 0, INPUT_MAX_WIDTH, 17);
                let widget = ui.add(group, widget);
                bind_field(editor, path.clone(), FieldBinding::Checkbox { widget });
            } else if *min >= i64::from(i32::MIN) && *max <= i64::from(i32::MAX) {
                let (min_i32, max_i32) = (*min as i32, *max as i32);
                let widget = SpinEdit::new()
                    .range(min_i32, max_i32)
                    .value(number.clamp(*min, *max) as i32)
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |value| {
                            Msg::Editor(EditorMsg::Int {
                                doc: doc.clone(),
                                path: path.clone(),
                                value: i64::from(value),
                            })
                        }
                    })
                    .bounds(0, 0, INPUT_MAX_WIDTH, 21);
                let widget = ui.add(group, widget);
                bind_field(editor, path.clone(), FieldBinding::IntSpin { widget });
            } else {
                let widget = Edit::new(number.to_string())
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |text| {
                            Msg::Editor(EditorMsg::IntText {
                                doc: doc.clone(),
                                path: path.clone(),
                                text,
                            })
                        }
                    })
                    .bounds(0, 0, INPUT_MAX_WIDTH, 21);
                let widget = ui.add(group, widget);
                bind_field(editor, path.clone(), FieldBinding::IntEdit { widget });
            }
            let has_gfx_picker = field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(_)) | Role::DollGraphic));
            if has_gfx_picker {
                let button = ui.add(
                    group,
                    Button::new("\u{2026}")
                        .hint("Choose a graphic")
                        .on_click(Msg::Editor(EditorMsg::OpenGfxPicker {
                            doc: doc_key.clone(),
                            path: path.clone(),
                        }))
                        .bounds(0, 0, 22, 21),
                );
                editor.gfx_picker_buttons.insert(path.clone(), button);
                picker = Some(button);
            }
            if let Some(unit) = &unit {
                let widget = ui.add(
                    group,
                    Label::new(unit.as_str()).bounds(0, 0, UNIT_WIDTH, 14),
                );
                unit_label = Some(widget);
            }
        }
        (FieldType::String { max_length }, _) => {
            let text = match value {
                Some(Value::Str(text)) => text.clone(),
                _ => String::new(),
            };
            let widget = Edit::new(&text)
                .max_length(*max_length as usize)
                .hint(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let path = path.clone();
                    move |value| {
                        Msg::Editor(EditorMsg::Str {
                            doc: doc.clone(),
                            path: path.clone(),
                            value,
                            coalesce: true,
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 21);
            let widget = ui.add(group, widget);
            bind_field(editor, path.clone(), FieldBinding::Str { widget });
            if let Some(unit) = &unit {
                let widget = ui.add(
                    group,
                    Label::new(unit.as_str()).bounds(0, 0, UNIT_WIDTH, 14),
                );
                unit_label = Some(widget);
            }
        }
        (FieldType::Bool, _) => {
            let checked = matches!(value, Some(Value::Bool(true)));
            let widget = CheckBox::new("")
                .checked(checked)
                .hint(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let path = path.clone();
                    move |value| {
                        Msg::Editor(EditorMsg::Bool {
                            doc: doc.clone(),
                            path: path.clone(),
                            value,
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 17);
            let widget = ui.add(group, widget);
            bind_field(editor, path.clone(), FieldBinding::Bool { widget });
        }
        (FieldType::Enum { name }, _) => {
            let variants = schema
                .and_then(|schema| schema.enum_def(name))
                .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let (items, selected) = enum_items(&variants, value);
            let mut combo = ComboBox::new()
                .style(ComboStyle::DropDownList)
                .items(items)
                .hint(help.clone())
                .on_change({
                    let doc = doc_key.clone();
                    let path = path.clone();
                    move |row| {
                        Msg::Editor(EditorMsg::Enum {
                            doc: doc.clone(),
                            path: path.clone(),
                            row: row.unwrap_or(usize::MAX),
                        })
                    }
                })
                .bounds(0, 0, INPUT_MAX_WIDTH, 21);
            if let Some(row) = selected {
                combo = combo.selected(row);
            }
            let widget = ui.add(group, combo);
            bind_field(
                editor,
                path.clone(),
                FieldBinding::Enum {
                    widget,
                    schema_table: schema_table.to_owned(),
                    enum_name: name.clone(),
                },
            );
            if let Some(unit) = &unit {
                let widget = ui.add(
                    group,
                    Label::new(unit.as_str()).bounds(0, 0, UNIT_WIDTH, 14),
                );
                unit_label = Some(widget);
            }
        }
        (FieldType::Struct(_), _) => {
            ui.add(
                group,
                Label::new("(nested record)").bounds(0, 0, INPUT_MAX_WIDTH, 14),
            );
        }
        (FieldType::List { .. }, _) => {}
    }

    let mut hint_handle = None;
    if let Some(kind) = hint_kind(schema_table, field) {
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
            label: field_label(field),
            help,
        },
    );
    ScalarCell {
        path,
        field: field.clone(),
        label,
        unit: unit_label,
        hint: hint_handle,
        picker,
    }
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
        .row_resize(false)
        .indicator(false)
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
        let mut grid_column = GridColumn::new(column.label.clone())
            .width(column_width(&column.ty, column.reference))
            .alignment(
                if (matches!(column.ty, FieldType::Int { .. }) || column.computed.is_some())
                    && !column.reference
                {
                    Alignment::Right
                } else {
                    Alignment::Left
                },
            );
        grid_column = if column.computed.is_some() {
            grid_column.read_only()
        } else {
            match &column.ty {
                _ if column.reference => grid_column.app_edit(),
                FieldType::Int { .. } | FieldType::String { .. } => {
                    grid_column.edit(GridEdit::Text)
                }
                FieldType::Bool => grid_column.check(),
                FieldType::Enum { name } => {
                    let variants = schema
                        .and_then(|schema| schema.enum_def(name))
                        .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                        .unwrap_or_default();
                    grid_column.combo(variants)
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
    let (columns, item_fields) = columns_for_item(item);
    let nested_fields: Vec<Field> = item_fields
        .iter()
        .filter(|field| matches!(field.ty, FieldType::List { .. }))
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

    let outer_caption_field = item_fields
        .iter()
        .find(|field| field.reference.is_some())
        .or_else(|| {
            item_fields
                .iter()
                .find(|field| matches!(field.ty, FieldType::String { .. }))
        })
        .cloned();
    editor.grids.insert(
        list_path.clone(),
        GridBinding {
            grid,
            path: list_path.clone(),
            schema_table: schema_table.to_owned(),
            item_fields: item_fields.clone(),
            columns,
            cell_icons: RefCell::new(Vec::new()),
            parent: None,
            tab_index,
            fixed_len,
            summary,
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
            let (columns, item_fields) = columns_for_item(inner_item);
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
                    path,
                    schema_table: schema_table.to_owned(),
                    item_fields,
                    columns,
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
                },
            );
            nested_cells.push(NestedCell {
                field_name: nested_field.name.clone(),
                label,
                explanation,
                grid,
                buttons,
                summary,
            });
        }
    }

    ListCell {
        path: list_path.clone(),
        field: field.clone(),
        explanation,
        grid,
        buttons,
        summary,
        nested: nested_cells,
    }
}

fn enum_items(variants: &[String], value: Option<&Value>) -> (Vec<String>, Option<usize>) {
    let mut items = variants.to_vec();
    match value {
        Some(Value::Enum(variant)) => {
            if let Some(index) = variants.iter().position(|candidate| candidate == variant) {
                (items, Some(index))
            } else {
                items.push(format!("Unknown ({variant})"));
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

fn columns_for_item(item: &FieldType) -> (Vec<GridColumnSpec>, Vec<Field>) {
    match item {
        FieldType::Struct(fields) => {
            let item_fields: Vec<Field> = fields
                .iter()
                .filter(|field| !hidden_field(field, false))
                .cloned()
                .collect();
            let mut columns: Vec<GridColumnSpec> = item_fields
                .iter()
                .map(|field| GridColumnSpec {
                    field: Some(field.clone()),
                    label: field_label(field),
                    ty: field.ty.clone(),
                    reference: field.reference.is_some(),
                    computed: None,
                })
                .collect();
            if let Some(rate_field) = drop_rate_field(&item_fields) {
                columns.push(GridColumnSpec {
                    field: None,
                    label: "Chance".to_owned(),
                    ty: FieldType::String { max_length: 32 },
                    reference: false,
                    computed: Some(ComputedColumn::DropRatePercent {
                        field: rate_field.name.clone(),
                    }),
                });
            }
            (columns, item_fields)
        }
        other => (
            vec![GridColumnSpec {
                field: None,
                label: "Value".to_owned(),
                ty: other.clone(),
                reference: false,
                computed: None,
            }],
            Vec::new(),
        ),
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
    sim_session: &SimState,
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
            .align(Align::Bottom)
            .bounds(0, 0, FALLBACK_WIDTH, HELP_PANE_HEIGHT),
    );
    let window_color = ui.scheme().window;
    let help_background = ui.add(
        help_pane,
        Canvas::new()
            .align(Align::Client)
            .color(window_color)
            .bounds(0, 0, FALLBACK_WIDTH, HELP_PANE_HEIGHT),
    );
    let help_title_label = ui.add(
        help_pane,
        Label::new("")
            .bold(true)
            .auto_size(false)
            .show_accel_char(false)
            .bounds(10, 4, FALLBACK_WIDTH - 20, 15),
    );
    let help_body_label = ui.add(
        help_pane,
        Label::new("")
            .auto_size(false)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(10, 19, FALLBACK_WIDTH - 20, HELP_PANE_HEIGHT - 20),
    );
    let identity = ui.add(
        header,
        GroupBox::new("Record")
            .anchors(Anchors::LEFT | Anchors::TOP)
            .bounds(0, 0, 200, 80),
    );
    let key_label = ui.add(
        identity,
        Label::new(format!("Key: {}", target.key))
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(FIELD_X, 19, 200, 14),
    );
    let pages = ui.add(
        root,
        PageControl::new().align(Align::Client).on_change({
            let doc = doc_key.clone();
            move |index| {
                Msg::Editor(EditorMsg::TabSelected {
                    doc: doc.clone(),
                    index,
                })
            }
        }),
    );
    let probe_doc = doc_key.clone();
    ui.add(
        root,
        Canvas::new()
            .visible(false)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM)
            .bounds(0, 0, 1, 1)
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
        help_background,
        help_title_label,
        help_body_label,
        fields: BTreeMap::new(),
        field_order: Vec::new(),
        grids: BTreeMap::new(),
        gfx_picker_buttons: BTreeMap::new(),
        preview: None,
        sim: None,
        sim_tab: None,
        active_tab: 0,
        help_title: RefCell::new(String::new()),
        help_body: RefCell::new(String::new()),
        width: Cell::new(FALLBACK_WIDTH),
        preview_height: 0,
        header_layout: HeaderLayout {
            group: identity,
            key_label,
            cells: Vec::new(),
        },
        tab_layouts: Vec::new(),
        hints: BTreeMap::new(),
        field_meta: BTreeMap::new(),
        field_tabs: BTreeMap::new(),
    };

    let schema = project.schema(&target.table).cloned();
    if let Some(schema) = schema {
        let record = project
            .tables
            .get(&target.table)
            .and_then(|records| records.get(&target.key))
            .cloned();
        if let Some(record) = record {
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
                    GROUP_X,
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
                    Some(&schema),
                    &schema.table,
                    &FieldPath::default(),
                    path,
                    field,
                    &record,
                );
                editor.header_layout.cells.push(cell);
            }

            let mut scalar_captions: Vec<String> = Vec::new();
            for field in &ordered {
                if hidden_field(field, false)
                    || tab_is_header(field)
                    || matches!(field.ty, FieldType::List { .. })
                {
                    continue;
                }
                let caption = scalar_tab_caption(field);
                if !scalar_captions.contains(&caption) {
                    scalar_captions.push(caption);
                }
            }
            scalar_captions.sort_by_key(|caption| tab_rank(&schema.table, caption));
            for caption in &scalar_captions {
                let description = schema
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("{caption} fields for {}.", schema.table));
                let tab = create_tab(ui, pages, doc_key, caption, description, true);
                editor.tab_layouts.push(tab);
            }

            for field in &ordered {
                if hidden_field(field, false) || tab_is_header(field) {
                    continue;
                }
                let path = FieldPath::default().field(&field.name);
                match &field.ty {
                    FieldType::List { item, .. } => {
                        let caption = field_tab_caption(field);
                        let description = field
                            .hints
                            .help
                            .clone()
                            .or_else(|| schema.description.clone())
                            .unwrap_or_default();
                        let tab = create_tab(ui, pages, doc_key, &caption, description, false);
                        let index = editor.tab_layouts.len();
                        editor.tab_layouts.push(tab);
                        let group = editor.tab_layouts[index].group;
                        let value = record.get(&field.name);
                        let cell = build_list_cell(
                            ui,
                            group,
                            doc_key,
                            &mut editor,
                            Some(&schema),
                            &schema.table,
                            &path,
                            field,
                            item,
                            value,
                            index,
                        );
                        editor.tab_layouts[index].items.push(TabItem::List(cell));
                        editor.field_tabs.insert(path, index);
                    }
                    _ => {
                        let caption = scalar_tab_caption(field);
                        let description = schema
                            .description
                            .clone()
                            .unwrap_or_else(|| format!("{caption} fields for {}.", schema.table));
                        let index = ensure_scalar_tab(
                            ui,
                            pages,
                            doc_key,
                            &mut editor,
                            &caption,
                            description,
                        );
                        let group = editor.tab_layouts[index].group;
                        let cell = build_scalar_cell(
                            ui,
                            group,
                            doc_key,
                            &mut editor,
                            Some(&schema),
                            &schema.table,
                            &FieldPath::default(),
                            path.clone(),
                            field,
                            &record,
                        );
                        editor.tab_layouts[index].items.push(TabItem::Scalar(cell));
                        editor.field_tabs.insert(path, index);
                    }
                }
            }
            if target.table == "npcs" {
                for tab in &mut editor.tab_layouts {
                    if tab.caption == "Associations" {
                        tab.description = "Links this NPC to a shop, inn, skill master or quest through its behaviour id.".to_owned();
                    }
                }
            }

            // Attach the shared combat simulator to the NPC Combat tab and to
            // a dedicated Combat tab on equipment items.
            let mut state = sim_session.clone();
            if state
                .attacker_class
                .as_ref()
                .and_then(|key| ClassInfo::from_project(project, key))
                .is_none()
            {
                let defaults = SimState::defaults_for_project(project);
                state.attacker_class = defaults.attacker_class;
                if state.equipment.values().all(Option::is_none) {
                    state.equipment = defaults.equipment;
                }
                state.base_stats = defaults.base_stats;
            }
            let comparison_item = if target.table == "npcs" {
                state.defender = Some(target.key.clone());
                state.mode = SimMode::PlayerMeleeNpc;
                None
            } else if target.table == "items" {
                let stats = ItemStats::from_record(project, Some(target.key.clone()), &record);
                slot_for_item_type(stats.item_type).map(|slot| {
                    state.mode = SimMode::PlayerMeleeNpc;
                    state.equipment.insert(slot, Some(target.key.clone()));
                    let has_defender = state
                        .defender
                        .as_ref()
                        .and_then(|key| NpcStats::from_project(project, key))
                        .is_some();
                    if !has_defender {
                        state.defender = mid_level_npc(project);
                    }
                    (slot, target.key.clone())
                })
            } else {
                None
            };
            let wants_sim = target.table == "npcs" || comparison_item.is_some();
            if wants_sim {
                let index = if let Some(index) = editor
                    .tab_layouts
                    .iter()
                    .position(|tab| tab.caption == "Combat")
                {
                    index
                } else {
                    let description = if target.table == "items" {
                        "Combat simulator with this item equipped on the attacker.".to_owned()
                    } else {
                        schema
                            .description
                            .clone()
                            .unwrap_or_else(|| "Combat fields and simulator.".to_owned())
                    };
                    let tab = create_tab(ui, pages, doc_key, "Combat", description, false);
                    let index = editor.tab_layouts.len();
                    editor.tab_layouts.push(tab);
                    index
                };
                let parent = editor.tab_layouts[index].group;
                let mut panel = build_sim_panel(
                    ui,
                    parent,
                    doc_key.clone(),
                    0,
                    0,
                    GROUP_WIDTH,
                    state,
                    SimPanelOptions { comparison_item },
                );
                refresh_sim_panel(ui, &mut panel, project);
                run_sim_panel(ui, &mut panel, project);
                editor.sim = Some(panel);
                editor.sim_tab = Some(index);
            }
        }

        let attached_schemas: Vec<Schema> = project
            .attached_schemas(&target.table)
            .into_iter()
            .cloned()
            .collect();
        for attached_schema in attached_schemas {
            let Some(records) = project
                .attached
                .get(&attached_schema.table)
                .and_then(|owners| owners.get(&target.key))
                .cloned()
            else {
                continue;
            };
            if records.is_empty() {
                continue;
            }
            let list_field = attached_schema.fields.iter().find(|field| {
                matches!(field.ty, FieldType::List { .. }) && !hidden_field(field, true)
            });
            let caption = list_field
                .map(field_tab_caption)
                .unwrap_or_else(|| humanize_name(&attached_schema.table));
            let description = list_field
                .and_then(|field| field.hints.help.clone())
                .or_else(|| attached_schema.description.clone())
                .unwrap_or_default();
            let tab = create_tab(ui, pages, doc_key, &caption, description, false);
            let index = editor.tab_layouts.len();
            editor.tab_layouts.push(tab);
            let group = editor.tab_layouts[index].group;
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
                                index,
                            );
                            editor.tab_layouts[index].items.push(TabItem::List(cell));
                            editor.field_tabs.insert(path, index);
                        }
                        _ => {
                            let cell = build_scalar_cell(
                                ui,
                                group,
                                doc_key,
                                &mut editor,
                                Some(&attached_schema),
                                &attached_schema.table,
                                &base,
                                path.clone(),
                                field,
                                attached_record,
                            );
                            editor.tab_layouts[index].items.push(TabItem::Scalar(cell));
                            editor.field_tabs.insert(path, index);
                        }
                    }
                }
            }
        }
    }

    add_used_by_tab(ui, pages, doc_key, &mut editor, project, refs, target);

    if let Some(first) = editor.tab_layouts.first() {
        editor.scroll = first.scroll;
    }
    refresh_record_editor(ui, &editor, project, thumbs);
    layout_editor(ui, &mut editor, FALLBACK_WIDTH);
    editor
}

fn add_used_by_tab(
    ui: &mut Ui<Msg>,
    pages: Handle<PageControl<Msg>>,
    doc_key: &DocKey,
    editor: &mut RecordEditor,
    project: &Project,
    refs: &RefIndex,
    target: &RecordRef,
) {
    let sites = refs.refs_to(&target.table, &target.key);
    let caption = format!("Used by ({})", sites.len());
    let description = "Records, maps and quests that reference this record.".to_owned();
    let tab = create_tab(ui, pages, doc_key, &caption, description, false);
    let index = editor.tab_layouts.len();
    editor.tab_layouts.push(tab);
    let group = editor.tab_layouts[index].group;
    let mut offset = FIELD_X + 2;
    if sites.is_empty() {
        ui.add(
            group,
            Label::new("(not referenced)").bounds(FIELD_X, offset + 3, 300, 14),
        );
        offset += 24;
    } else {
        for site in sites {
            let icon_table = match &site.source {
                Source::Record { table, .. } => table.as_str(),
                Source::Attached { table, .. } => table.as_str(),
                Source::Map { .. } => "maps",
                Source::Quest { .. } => "quests",
            };
            ui.add(
                group,
                LinkLabel::new(format_source_site(project, site))
                    .image(table_icon(icon_table))
                    .bounds(FIELD_X, offset + 1, 10, 15)
                    .on_click(Msg::Editor(EditorMsg::OpenSource {
                        source: site.source.clone(),
                    })),
            );
            offset += 22;
        }
    }
    let height = offset + 8;
    editor.tab_layouts[index].fixed_height = Some(height);
}

fn cell_trailing_width(cell: &ScalarCell) -> i32 {
    let mut width = 0;
    if cell.picker.is_some() {
        width += 4 + 22;
    }
    if cell.unit.is_some() {
        width += 4 + UNIT_WIDTH;
    }
    if cell.hint.is_some() {
        width += 4 + HINT_WIDTH;
    }
    width
}

fn measured_label_width(ui: &Ui<Msg>, cell: &ScalarCell) -> i32 {
    let caption = ui[cell.label].caption().to_owned();
    ui.text_size(&caption, false).width + 2
}

/// Reflows and redraws every tab for the editor's new width.
pub fn layout_editor(ui: &mut Ui<Msg>, editor: &mut RecordEditor, width: i32) {
    let width = width.max(320);
    editor.width.set(width);

    // Header strip: the preview and the identity group sit side by side when
    // the Record group can keep at least MIN_RECORD_WIDTH; otherwise the
    // identity group drops below the preview at full width.
    let preview_h = editor.preview_height;
    let preview_w = if preview_h > 0 {
        editor
            .preview
            .as_ref()
            .map(RecordPreview::host_width)
            .unwrap_or(PREVIEW_HOST_WIDTH)
            .min(width)
    } else {
        0
    };
    let stacked = preview_h > 0 && width < preview_w + MIN_RECORD_WIDTH + HEADER_RIGHT_MARGIN;
    let (identity_x, identity_w) = if preview_h > 0 && !stacked {
        (preview_w, (width - preview_w - HEADER_RIGHT_MARGIN).max(1))
    } else {
        (0, (width - HEADER_RIGHT_MARGIN).max(1))
    };
    let header_cells = editor.header_layout.cells.clone();
    let header_label_width = header_cells
        .iter()
        .map(|cell| measured_label_width(ui, cell))
        .max()
        .unwrap_or(0)
        .max(1);
    let max_trailing = header_cells
        .iter()
        .map(cell_trailing_width)
        .max()
        .unwrap_or(0);
    let header_available = (identity_w - 2 * TAB_MARGIN).max(1);
    let header_required = header_label_width + FIELD_GAP + max_trailing + MIN_INPUT_WIDTH;
    let max_header_cols = header_cells.len().max(1);
    let mut header_cols = 1;
    for candidate in (1..=max_header_cols).rev() {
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
    let fields_y = if stacked {
        HEADER_FIELDS_Y_STACKED
    } else {
        HEADER_FIELDS_Y
    };
    for (index, cell) in header_cells.iter().enumerate() {
        let col = index % header_cols;
        let x = TAB_MARGIN + col as i32 * (cell_w + HEADER_COLUMN_GAP);
        let y = fields_y + (index / header_cols) as i32 * ROW_HEIGHT;
        layout_scalar_at(ui, editor, cell, x, y, cell_w, header_label_width);
    }
    let header_rows = header_cells.len().div_ceil(header_cols) as i32;
    let pad_bottom = if stacked {
        HEADER_PAD_BOTTOM_STACKED
    } else {
        HEADER_PAD_BOTTOM
    };
    let identity_height = fields_y + (header_rows.saturating_sub(1)) * ROW_HEIGHT + 21 + pad_bottom;
    let (header_height, group_y, group_height) = if stacked {
        (preview_h + identity_height, preview_h, identity_height)
    } else {
        let height = preview_h.max(identity_height);
        (height, 0, height)
    };
    let header = editor.header;
    let header_group = editor.header_layout.group;
    let key_label = editor.header_layout.key_label;
    ui[header].set_bounds(0, 0, width, header_height);
    ui[header_group].set_bounds(identity_x, group_y, identity_w, group_height);
    ui[key_label].set_bounds(FIELD_X, 19, (identity_w - 2 * FIELD_X).max(20), 14);
    if let Some(preview_host) = editor.preview_host {
        let host_height = if stacked { preview_h } else { header_height };
        ui[preview_host].set_bounds(0, 0, preview_w, host_height);
    }

    let content_width = (width - TAB_CONTENT_WIDTH_DELTA).max(120);
    let cols = if width >= TWO_COLUMN_MIN_WIDTH { 2 } else { 1 };
    // The visible tab page's scroll box sets the height budget for list tabs.
    // When this runs before the first layout, fall back to the root panel size.
    let max_tab_height = editor
        .tab_layouts
        .get(editor.active_tab)
        .and_then(|tab| ui.widget_rect(tab.scroll))
        .filter(|rect| rect.height > 40)
        .map(|rect| rect.height - 4)
        .or_else(|| {
            ui.widget_rect(editor.root)
                .filter(|rect| rect.height > 80)
                .map(|rect| (rect.height - header_height - HELP_PANE_HEIGHT - 34).max(60))
        })
        .unwrap_or(110);
    let tab_count = editor.tab_layouts.len();
    for index in 0..tab_count {
        layout_tab(ui, editor, index, content_width, cols, max_tab_height);
    }
    if let Some(tab) = editor.tab_layouts.get(editor.active_tab) {
        editor.scroll = tab.scroll;
    }
    update_help(ui, editor);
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
    let available = (content_width - 2 * TAB_MARGIN).max(1);
    if let Some(height) = tab.fixed_height {
        let fixed_scalars: Vec<ScalarCell> = tab
            .items
            .iter()
            .filter_map(|item| match item {
                TabItem::Scalar(cell) => Some(cell.clone()),
                TabItem::List(_) => None,
            })
            .collect();
        let label_width = scalar_label_width(ui, &fixed_scalars, LABEL_WIDTH);
        for item in &tab.items {
            match item {
                TabItem::Scalar(cell) => {
                    layout_scalar_at(
                        ui,
                        editor,
                        cell,
                        TAB_MARGIN,
                        TAB_CONTENT_TOP,
                        available,
                        label_width,
                    );
                }
                TabItem::List(cell) => {
                    layout_list_cell(ui, cell, TAB_MARGIN, TAB_CONTENT_TOP, available, None);
                }
            }
        }
        ui[tab.group].set_bounds(0, 0, content_width, height);
        return;
    }

    let mut scalars = Vec::new();
    let mut lists = Vec::new();
    for item in &tab.items {
        match item {
            TabItem::Scalar(cell) => scalars.push(cell.clone()),
            TabItem::List(cell) => lists.push(cell.clone()),
        }
    }
    let mut y = TAB_CONTENT_TOP;
    if !scalars.is_empty() {
        let label_width = scalar_label_width(ui, &scalars, LABEL_WIDTH);
        let max_trailing = scalars.iter().map(cell_trailing_width).max().unwrap_or(0);
        let required = label_width + FIELD_GAP + max_trailing + MIN_INPUT_WIDTH;
        let mut cols = cols.max(1);
        while cols > 1 {
            let candidate = ((available - COLUMN_GAP * (cols - 1)) / cols).max(1);
            if candidate >= required {
                break;
            }
            cols = 1;
        }
        let cell_w = ((available - COLUMN_GAP * (cols - 1)) / cols).max(1);
        for (index, cell) in scalars.iter().enumerate() {
            let col = (index as i32) % cols;
            let row = (index as i32) / cols;
            let x = TAB_MARGIN + col * (cell_w + COLUMN_GAP);
            let cell_y = y + row * ROW_HEIGHT;
            layout_scalar_at(ui, editor, cell, x, cell_y, cell_w, label_width);
        }
        let rows = (scalars.len() as i32 + cols - 1) / cols;
        y += rows * ROW_HEIGHT;
    }
    let single_flat_list = lists.len() == 1 && lists[0].nested.is_empty();
    for cell in &lists {
        let fill_height = single_flat_list.then_some(max_tab_height);
        y = layout_list_cell(ui, cell, TAB_MARGIN, y, available, fill_height);
    }
    if editor.sim_tab == Some(index)
        && let Some(sim) = editor.sim.as_ref()
    {
        place_sim_panel(ui, sim, TAB_MARGIN, y, content_width - 2 * TAB_MARGIN);
        y += SIM_PANEL_HEIGHT + TAB_BOTTOM;
    }
    let height = (y + TAB_BOTTOM).max(60);
    ui[tab.group].set_bounds(0, 0, content_width, height);
}

fn scalar_label_width(ui: &Ui<Msg>, cells: &[ScalarCell], minimum: i32) -> i32 {
    cells
        .iter()
        .map(|cell| measured_label_width(ui, cell))
        .max()
        .unwrap_or(0)
        .max(minimum)
}

fn layout_scalar_at(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    cell: &ScalarCell,
    x: i32,
    y: i32,
    cell_width: i32,
    label_width: i32,
) {
    let trailing_width = cell_trailing_width(cell);
    let available = (cell_width - label_width - FIELD_GAP - trailing_width).max(0);
    let input_width = available.min(INPUT_MAX_WIDTH);
    let input_x = x + label_width + FIELD_GAP;

    ui[cell.label].set_bounds(x, y + 3, label_width, 14);

    match editor.fields.get_mut(&cell.path) {
        Some(FieldBinding::IntSpin { widget }) => {
            ui[*widget].set_bounds(input_x, y, input_width, 21);
        }
        Some(FieldBinding::IntEdit { widget }) => {
            ui[*widget].set_bounds(input_x, y, input_width, 21);
        }
        Some(FieldBinding::Str { widget }) => {
            ui[*widget].set_bounds(input_x, y, input_width, 21);
        }
        Some(FieldBinding::Bool { widget }) | Some(FieldBinding::Checkbox { widget }) => {
            ui[*widget].set_bounds(input_x, y + 2, input_width, 17);
        }
        Some(FieldBinding::Enum { widget, .. }) => {
            ui[*widget].set_bounds(input_x, y, input_width, 21);
        }
        Some(FieldBinding::Ref { field }) => {
            field.move_to(ui, input_x, y, input_width);
        }
        None => {}
    }

    let mut trailing_x = input_x + input_width;
    if let Some(picker) = cell.picker {
        trailing_x += 4;
        ui[picker].set_bounds(trailing_x, y, 22, 21);
        trailing_x += 22;
    }
    if let Some(unit) = cell.unit {
        trailing_x += 4;
        ui[unit].set_bounds(trailing_x, y + 3, UNIT_WIDTH, 14);
        trailing_x += UNIT_WIDTH;
    }
    if let Some(hint) = cell.hint {
        trailing_x += 4;
        ui[hint].set_bounds(trailing_x, y + 3, HINT_WIDTH, 14);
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

fn layout_list_cell(
    ui: &mut Ui<Msg>,
    cell: &ListCell,
    x: i32,
    y: i32,
    width: i32,
    max_height: Option<i32>,
) -> i32 {
    let mut cursor = y;
    if let Some(explanation) = cell.explanation {
        let text = ui[explanation].caption().to_owned();
        let height = wrapped_label_height(ui, &text, width);
        ui[explanation].set_bounds(x, cursor, width, height);
        cursor += height + 1;
    }
    let has_buttons = !cell.buttons.is_empty();
    let grid_width = if has_buttons {
        (width - BUTTON_COLUMN).max(1)
    } else {
        width
    };
    let rows = ui[cell.grid].rows();
    let grid_height = if let Some(max_height) = max_height {
        let reserve = if cell.summary.is_some() {
            1 + 15 + TAB_BOTTOM
        } else {
            1 + TAB_BOTTOM
        };
        (max_height - cursor - reserve).max(24)
    } else {
        grid_height_for_rows(rows)
    };
    let grid_y = cursor;
    ui[cell.grid].set_bounds(x, grid_y, grid_width, grid_height);
    if has_buttons {
        layout_buttons(ui, &cell.buttons, x + grid_width + BUTTON_GAP, grid_y);
    }
    let mut left_cursor = grid_y + grid_height + 1;
    if let Some(summary) = cell.summary {
        ui[summary].set_bounds(x, left_cursor, grid_width, 14);
        left_cursor += 15;
    }
    let right_bottom = if has_buttons {
        grid_y + buttons_height(cell.buttons.len())
    } else {
        grid_y
    };
    cursor = left_cursor.max(right_bottom);
    // Nested lists stay to the left of the outer button column so the hint
    // text, heading and grid can never be painted under Add/Remove/Up/Down.
    let nested_available = if has_buttons { grid_width } else { width };
    for nested in &cell.nested {
        let heading = ui[nested.label].caption().to_owned();
        let heading_height = wrapped_label_height(ui, &heading, nested_available).max(16);
        ui[nested.label].set_bounds(x, cursor, nested_available, heading_height);
        cursor += heading_height + 1;
        if let Some(explanation) = nested.explanation {
            let text = ui[explanation].caption().to_owned();
            let height = wrapped_label_height(ui, &text, nested_available);
            ui[explanation].set_bounds(x, cursor, nested_available, height);
            cursor += height + 1;
        }
        let nested_buttons = !nested.buttons.is_empty();
        let nested_width = if nested_buttons {
            (nested_available - BUTTON_COLUMN).max(1)
        } else {
            nested_available
        };
        let rows = ui[nested.grid].rows();
        let nested_height = (((rows as i32) + 1) * 24 + 4).clamp(56, NESTED_GRID_HEIGHT);
        let nested_y = cursor;
        ui[nested.grid].set_bounds(x, nested_y, nested_width, nested_height);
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
    let _ = (&cell.path, &cell.field);
    cursor
}

fn update_help(ui: &mut Ui<Msg>, editor: &RecordEditor) {
    let width = editor.width.get().max(200);
    let title = editor.help_title.borrow().clone();
    let body = editor.help_body.borrow().clone();
    let title_visible = !title.is_empty();
    let label_width = (width - 20).max(80);
    let body_y = if title_visible { 19 } else { 4 };
    ui[editor.help_title_label].set_caption(title);
    ui[editor.help_title_label].set_visible(title_visible);
    ui[editor.help_title_label].set_bounds(10, 4, label_width, 15);
    ui[editor.help_body_label].set_caption(body);
    ui[editor.help_body_label].set_bounds(
        10,
        body_y,
        label_width,
        (HELP_PANE_HEIGHT - body_y - 1).max(1),
    );
    let scheme = ui.scheme().clone();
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

/// Updates the description pane from the focused widget or the active tab.
pub fn refresh_help(ui: &mut Ui<Msg>, editor: &RecordEditor, _project: &Project) {
    let focused = ui.focused();
    refresh_help_for_focus(ui, editor, focused);
}

/// Updates the description pane for the widget with focus, mapping its id to a field.
pub fn refresh_help_for_focus(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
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
                let column = ui[grid.grid]
                    .selection()
                    .map(|((_, col), _)| col)
                    .or_else(|| ui[grid.grid].caret().map(|(_, col)| col));
                if let Some(column) = column
                    && let Some(spec) = grid.columns.get(column)
                    && let Some(field) = &spec.field
                {
                    focused = Some((field_label(field), field_help(field)));
                }
                break;
            }
        }
    }
    let active_tab = editor.tab_layouts.get(editor.active_tab);
    let list_tab = active_tab.is_some_and(|tab| {
        tab.items
            .iter()
            .any(|item| matches!(item, TabItem::List(_)))
    });
    let (title, body) = match focused {
        Some(help) => help,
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
    update_help(ui, editor);
}

/// Selects a tab by index, showing it immediately and updating the help pane.
pub fn select_tab(ui: &mut Ui<Msg>, editor: &mut RecordEditor, project: &Project, index: usize) {
    if index >= editor.tab_layouts.len() {
        return;
    }
    editor.active_tab = index;
    editor.scroll = editor.tab_layouts[index].scroll;
    let pages = editor.pages;
    if ui[pages].active_page() != index {
        ui[pages].set_active_page(index);
    }
    let sheets: Vec<Handle<TabSheet>> = editor.tab_layouts.iter().map(|tab| tab.sheet).collect();
    for (i, sheet) in sheets.into_iter().enumerate() {
        ui[sheet].set_visible(i == index);
    }
    // Keep focus on the page control rather than in a field so the description
    // pane's empty state shows this tab's description until a field is focused.
    ui.focus(pages);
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
        .position(|tab| tab.caption == caption)
    else {
        return false;
    };
    select_tab(ui, editor, project, index);
    true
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
    let (name, what) = match &site.source {
        Source::Record { table, key } => {
            let name = record_display_name(project, table, key);
            let what = format_field_path(project.schema(table), path);
            (name, what)
        }
        Source::Attached {
            owner_table,
            owner_key,
            table,
            index: _,
        } => {
            let name = record_display_name(project, owner_table, owner_key);
            let what = format_field_path(project.schema(table), path);
            (name, what)
        }
        Source::Map { key, site } => {
            let name = record_display_name(project, "maps", key);
            let what = match site {
                eostudio_core::index::MapSite::Spawn { index } => {
                    format!("NPC spawn #{}", index + 1)
                }
                eostudio_core::index::MapSite::Warp { x, y } => {
                    format!("Warp at ({x}, {y})")
                }
                eostudio_core::index::MapSite::Chest { index } => {
                    format!("Chest item #{}", index + 1)
                }
            };
            (name, what)
        }
        Source::Quest { key } => {
            let name = record_display_name(project, "quests", key);
            let what = format_field_path(None, path);
            let what = if what.is_empty() {
                "Quest reference".to_owned()
            } else {
                what
            };
            (name, what)
        }
    };
    format!("{name} \u{2014} {what}")
}

/// Renders a field path with schema labels and 1-based list positions:
/// `drops[0].item_id` becomes `Drops #1 Item`.
fn format_field_path(schema: Option<&Schema>, path: &FieldPath) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut current_fields: Option<&[Field]> = schema.map(|schema| schema.fields.as_slice());
    let mut current_type: Option<&FieldType> = None;
    for token in tokenize_path(path.as_str()) {
        match token {
            PathToken::Field(name) => {
                let field =
                    current_fields.and_then(|fields| fields.iter().find(|f| f.name == name));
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
                        humanize_name(&name)
                    }
                };
                parts.push(label);
            }
            PathToken::Index(index) => {
                let position = index.parse::<usize>().map(|value| value + 1).ok();
                if let Some(last) = parts.last_mut() {
                    match position {
                        Some(position) => last.push_str(&format!(" #{position}")),
                        None => last.push_str(&format!(" [{index}]")),
                    }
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
            }
        }
    }
    parts.join(" ")
}

enum PathToken {
    Field(String),
    Index(String),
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
                let start = index;
                while index < chars.len() && chars[index] != ']' {
                    index += 1;
                }
                let value: String = chars[start..index].iter().collect();
                tokens.push(PathToken::Index(value));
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

/// Updates every bound widget from the current project model.
pub fn refresh_record_editor(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    thumbs: Option<&ThumbService>,
) {
    for (path, binding) in &editor.fields {
        refresh_binding(ui, &editor.target, project, path, binding, thumbs);
    }
    for grid in editor.grids.values() {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    for (path, hint) in &editor.hints {
        refresh_hint(ui, project, &editor.target, path, hint);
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
    refresh_help(ui, editor, project);
}

/// Updates only one field widget.
pub fn refresh_field(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
    project: &Project,
    path: &FieldPath,
    thumbs: Option<&ThumbService>,
) {
    if let Some(binding) = editor.fields.get(path) {
        refresh_binding(ui, &editor.target, project, path, binding, thumbs);
    }
    if let Some(hint) = editor.hints.get(path) {
        refresh_hint(ui, project, &editor.target, path, hint);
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
    refresh_help(ui, editor, project);
}

/// Updates only one list grid, plus any outer grid or nested child grids
/// whose display depends on it.
pub fn refresh_grid_field(
    ui: &mut Ui<Msg>,
    editor: &RecordEditor,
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
    refresh_help(ui, editor, project);
}

/// Moves the selected outer row of every nested list under `outer_path`,
/// updating the shared row cell and the nested grid's current path key.
pub fn select_nested_row(editor: &mut RecordEditor, outer_path: &FieldPath, row: usize) {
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
        ui[grid_handle].select(Some((row, 0)));
    }
    refresh_help(ui, editor, project);
    true
}

/// Focuses the first field of the record form and scrolls it into view.
pub fn focus_first_field(ui: &mut Ui<Msg>, editor: &RecordEditor) -> bool {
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
        FieldBinding::Enum { widget, .. } => focus_widget_maybe_scroll(ui, scroll, *widget),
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
    let before = ui[scroll].position();
    ui.focus(widget);
    // bevel scrolls a focused child into view itself when its layout is current; only
    // apply the app-side fallback when it did not move the scroll box.
    if ui[scroll].position() == before {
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
    let position = ui[scroll].position();
    ui[scroll].scroll_to(Point::new(
        (position.x + delta.x).max(0),
        (position.y + delta.y).max(0),
    ));
}

fn refresh_binding(
    ui: &mut Ui<Msg>,
    target: &RecordRef,
    project: &Project,
    path: &FieldPath,
    binding: &FieldBinding,
    thumbs: Option<&ThumbService>,
) {
    match binding {
        FieldBinding::IntSpin { widget } => {
            if let Ok(Value::Int(number)) = edit::value_at(project, target, path) {
                let min = i64::from(ui[*widget].min());
                let max = i64::from(ui[*widget].max());
                let clamped = number.clamp(min, max) as i32;
                ui[*widget].set_value(clamped);
            }
        }
        FieldBinding::IntEdit { widget } => {
            if let Ok(value) = edit::value_at(project, target, path)
                && let Value::Int(number) = value
            {
                let text = number.to_string();
                if ui[*widget].text() != text {
                    ui[*widget].set_text(text);
                }
            }
        }
        FieldBinding::Str { widget } => {
            if let Ok(Value::Str(text)) = edit::value_at(project, target, path)
                && ui[*widget].text() != text
            {
                ui[*widget].set_text(text);
            }
        }
        FieldBinding::Bool { widget } => {
            if let Ok(Value::Bool(checked)) = edit::value_at(project, target, path)
                && ui[*widget].is_checked() != checked
            {
                ui[*widget].set_checked(checked);
            }
        }
        FieldBinding::Checkbox { widget } => {
            let checked = match edit::value_at(project, target, path) {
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
            let variants = project
                .schema(schema_table)
                .and_then(|schema| schema.enum_def(enum_name))
                .map(|definition| definition.values.keys().cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let value = edit::value_at(project, target, path).ok();
            let (items, selected) = enum_items(&variants, value.as_ref());
            ui[*widget].set_items(items);
            ui[*widget].select(selected);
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
    let value = edit::value_at(project, target, path).ok();
    if let Some(result) = compute_hint(hint.kind, value.as_ref()) {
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
        return format_ref_value(project, info.table.as_deref(), &info.value).0;
    }
    match edit::value_at(project, target, &path) {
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

fn refresh_grid(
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
            *grid.cell_icons.borrow_mut() = Vec::new();
            return;
        }
        let caption = outer_row_caption(project, target, parent, row);
        ui[parent.label].set_caption(format!("{} of {caption}", parent.list_label));
        match edit::value_at(project, target, &grid.path) {
            Ok(Value::List(rows)) => rows,
            _ => Vec::new(),
        }
    } else {
        match edit::value_at(project, target, &grid.path) {
            Ok(Value::List(rows)) => rows,
            _ => Vec::new(),
        }
    };
    let schema = project.schema(&grid.schema_table);
    let mut cells: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    let mut icons: Vec<Vec<Option<ThumbKey>>> = Vec::with_capacity(rows.len());
    let mut images: Vec<Vec<Option<bevel::Image>>> = Vec::with_capacity(rows.len());
    let mut errors: Vec<Vec<bool>> = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut row_text = Vec::with_capacity(grid.columns.len());
        let mut row_icons = Vec::with_capacity(grid.columns.len());
        let mut row_images = Vec::with_capacity(grid.columns.len());
        let mut row_errors = Vec::with_capacity(grid.columns.len());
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
            }
            cells.push(row_text);
            icons.push(row_icons);
            images.push(row_images);
            errors.push(row_errors);
            continue;
        }
        for column in &grid.columns {
            let text;
            let mut icon_key = None;
            let mut image = None;
            let mut error = false;
            if let Some(computed) = &column.computed {
                match computed {
                    ComputedColumn::DropRatePercent { field } => {
                        text = match row {
                            Value::Struct(record) => match record.get(field) {
                                Some(Value::Int(rate)) => format_drop_percent(*rate),
                                _ => String::new(),
                            },
                            _ => String::new(),
                        };
                    }
                }
            } else if let Some(field) = &column.field
                && let Value::Struct(record) = row
            {
                let value = record.get(&field.name);
                let target_table = if column.reference {
                    schema.and_then(|schema| {
                        edit::field_reference_table(field, &grid.item_fields, schema, record)
                    })
                } else {
                    None
                };
                if column.reference {
                    let cell = grid_ref_cell(project, target_table.as_deref(), value, thumbs);
                    text = cell.text;
                    icon_key = cell.icon_key;
                    image = cell.image;
                    error = cell.error;
                } else {
                    text = format_grid_value(project, &column.ty, false, None, value, schema);
                }
            } else if column.field.is_none() {
                text = format_grid_value(project, &column.ty, false, None, Some(row), schema);
            } else {
                text = String::new();
            }
            row_text.push(text);
            row_icons.push(icon_key);
            row_images.push(image);
            row_errors.push(error);
        }
        cells.push(row_text);
        icons.push(row_icons);
        images.push(row_images);
        errors.push(row_errors);
    }
    // Size columns to fit the header caption and the widest cell (with a
    // reasonable cap); narrower grids get a horizontal scroll bar instead of
    // clipped captions.
    for (col, spec) in grid.columns.iter().enumerate() {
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
            .is_none_or(|column| column.get_width() != width)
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
    *grid.cell_icons.borrow_mut() = icons;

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
        let percent = format_drop_percent(total);
        let warn = total > 64_000;
        let caption = if warn {
            format!("Total drop chance: {percent} (exceeds 100%)")
        } else {
            format!("Total drop chance: {percent}")
        };
        ui[summary].set_caption(caption);
        ui[summary].set_text_color(Some(if warn {
            TextColor::Role(ColorRole::ErrorText)
        } else {
            TextColor::Role(ColorRole::GrayText)
        }));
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
    thumbs: Option<&ThumbService>,
) -> GridRefCell {
    let fallback = table_icon(table.unwrap_or(""));
    let value = value.cloned().unwrap_or(Value::Ref(RefValue::None));
    let mut icon_key = None;
    let (text, error) = match &value {
        Value::Ref(RefValue::Key(key)) => match table {
            Some(table) => {
                if let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
                {
                    icon_key = record_icon(project, table, record).map(|mut icon| {
                        icon.size = eostudio::thumbs::ThumbSize::Small16;
                        icon
                    });
                    (record_display_name(project, table, key), false)
                } else if (table == "maps" || table == "quests")
                    && record_exists(project, table, key)
                {
                    (record_display_name(project, table, key), false)
                } else {
                    (format!("missing: {}", key.as_str()), true)
                }
            }
            None => (format!("unresolved: {}", key.as_str()), true),
        },
        Value::Ref(RefValue::Dangling(id)) => (format!("dangling #{id}"), true),
        Value::Ref(RefValue::None) | Value::Int(0) => ("(none)".to_owned(), false),
        Value::Int(number) => (format!("id {number}"), true),
        _ => ("(none)".to_owned(), false),
    };
    let image = match (&icon_key, thumbs) {
        (Some(key), Some(service)) => service
            .request(key.clone())
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback,
    };
    GridRefCell {
        text,
        icon_key,
        image: Some(image),
        error,
    }
}

fn format_grid_value(
    project: &Project,
    ty: &FieldType,
    reference: bool,
    target_table: Option<&str>,
    value: Option<&Value>,
    schema: Option<&Schema>,
) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if reference {
        return format_ref_value(project, target_table, value).0;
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
                variant.clone()
            } else {
                format!("Unknown ({variant})")
            }
        }
        (FieldType::Enum { .. }, Value::Int(number)) => format!("Unknown ({number})"),
        (FieldType::List { .. }, Value::List(items)) => format!("{} item(s)", items.len()),
        (FieldType::Struct(_), Value::Struct(_)) => "{...}".to_owned(),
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

fn format_ref_value(project: &Project, table: Option<&str>, value: &Value) -> (String, bool, bool) {
    match value {
        Value::Ref(RefValue::None) => ("(none)".to_owned(), false, false),
        Value::Ref(RefValue::Dangling(id)) => (format!("dangling id {id}"), true, false),
        Value::Ref(RefValue::Key(key)) => {
            let Some(table) = table else {
                return (format!("unresolved: {key}"), true, false);
            };
            if record_exists(project, table, key) {
                (record_display_name(project, table, key), false, true)
            } else {
                (format!("missing: {key}"), true, false)
            }
        }
        Value::Int(0) => ("(none)".to_owned(), false, false),
        Value::Int(number) => (format!("id {number}"), false, false),
        _ => ("(none)".to_owned(), false, false),
    }
}

fn record_exists(project: &Project, table: &str, key: &Key) -> bool {
    match table {
        "maps" => project.maps.contains_key(key),
        "quests" => project.quests.contains_key(key),
        _ => project
            .tables
            .get(table)
            .is_some_and(|records| records.contains_key(key)),
    }
}

fn record_display_name(project: &Project, table: &str, key: &Key) -> String {
    match table {
        "maps" => project
            .maps
            .get(key)
            .map(|map| map.header.name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| key.to_string()),
        "quests" => project
            .quests
            .get(key)
            .map(|_| key.to_string())
            .unwrap_or_else(|| key.to_string()),
        _ => {
            let schema = project.schema(table);
            let record = project
                .tables
                .get(table)
                .and_then(|records| records.get(key));
            if let (Some(schema), Some(record)) = (schema, record)
                && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
                && let Some(Value::Str(name)) = record.get(&field.name)
                && !name.is_empty()
            {
                return name.clone();
            }
            key.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eostudio_core::index::MapSite;
    use eostudio_core::keys::Key;
    use eostudio_core::map::{MapGraphicLayer, MapHeader, ProjectMap};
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

    fn empty_map(name: &str) -> ProjectMap {
        ProjectMap {
            header: MapHeader {
                rid: [0, 0],
                name: name.to_owned(),
                map_type: 0,
                timed_effect: 0,
                music_id: 0,
                music_control: 0,
                ambient_sound_id: 0,
                width: 10,
                height: 10,
                fill_tile: 0,
                map_available: true,
                can_scroll: true,
                relog_x: 0,
                relog_y: 0,
                reserved_header_byte: 0,
            },
            npcs: Vec::new(),
            legacy_door_keys: Vec::new(),
            items: Vec::new(),
            tile_spec_rows: Vec::new(),
            warp_rows: Vec::new(),
            graphic_layers: std::array::from_fn(|_| MapGraphicLayer { rows: Vec::new() }),
            signs: Vec::new(),
        }
    }

    fn test_project() -> Project {
        let mut project = Project::from_preset("0.3.x", "Format", "0.3.x").expect("preset");
        let npc = named_record(&project, "npcs", "Christmas Doll");
        project.insert_record("npcs", key("christmas_doll"), npc);
        let item = named_record(&project, "items", "Bow");
        project.insert_record("items", key("bow"), item);
        let shop = named_record(&project, "shops", "Smith");
        project.insert_record("shops", key("smith"), shop);
        project.insert_map(key("aeven"), empty_map("Aeven"));
        project.insert_quest(
            key("tutorial"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: String::new(),
            },
        );
        project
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
            "Christmas Doll \u{2014} Drops #1 Item"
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
            "Bow \u{2014} Class requirement"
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
            "Smith \u{2014} Crafts #1 Ingredients #3 Ingredient"
        );
    }

    #[test]
    fn used_by_formats_map_sites_with_map_name() {
        let project = test_project();
        let spawn = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite::Spawn { index: 0 },
            },
            path: FieldPath::new("spawns[0].npc"),
        };
        assert_eq!(
            format_source_site(&project, &spawn),
            "Aeven \u{2014} NPC spawn #1"
        );
        let warp = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite::Warp { x: 12, y: 3 },
            },
            path: FieldPath::new("warps[12,3].to.map"),
        };
        assert_eq!(
            format_source_site(&project, &warp),
            "Aeven \u{2014} Warp at (12, 3)"
        );
        let chest = RefSite {
            source: Source::Map {
                key: key("aeven"),
                site: MapSite::Chest { index: 4 },
            },
            path: FieldPath::new("chests[4].item"),
        };
        assert_eq!(
            format_source_site(&project, &chest),
            "Aeven \u{2014} Chest item #5"
        );
    }

    #[test]
    fn used_by_falls_back_to_quest_key_and_humanised_path() {
        let project = test_project();
        let empty = RefSite {
            source: Source::Quest {
                key: key("tutorial"),
            },
            path: FieldPath::new(""),
        };
        assert_eq!(
            format_source_site(&project, &empty),
            "tutorial \u{2014} Quest reference"
        );
        let path = RefSite {
            source: Source::Quest {
                key: key("tutorial"),
            },
            path: FieldPath::new("reward.item"),
        };
        assert_eq!(
            format_source_site(&project, &path),
            "tutorial \u{2014} Reward Item"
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
    fn grid_ref_cell_marks_missing_and_dangling_references() {
        let project = test_project();
        let missing = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Key(key("ghost")))),
            None,
        );
        assert_eq!(missing.text, "missing: ghost");
        assert!(
            missing.error,
            "missing reference cells use the error colour"
        );
        let dangling = grid_ref_cell(
            &project,
            Some("items"),
            Some(&Value::Ref(RefValue::Dangling(42))),
            None,
        );
        assert_eq!(dangling.text, "dangling #42");
        assert!(
            dangling.error,
            "dangling reference cells use the error colour"
        );
    }

    #[test]
    fn drop_rate_and_talk_rate_hints_are_computed_generically() {
        assert_eq!(
            compute_hint(HintKind::DropRate, Some(&Value::Int(19_200))).map(|hint| hint.text),
            Some("30.00%".to_owned())
        );
        assert_eq!(
            compute_hint(HintKind::TalkRate, Some(&Value::Int(50))).map(|hint| hint.text),
            Some("50% chance".to_owned())
        );
        assert!(
            compute_hint(HintKind::TalkRate, Some(&Value::Int(120))).is_some_and(|hint| hint.warn)
        );
    }
}
