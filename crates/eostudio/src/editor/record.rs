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
//! string fields show their encoding range or maximum length in a dim label and
//! their tooltip. Reserved fields are hidden. Attached tables (drops, talk) get
//! their own tabs.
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
    Edit, Grid, GridColumn, GridEdit, GroupBox, Handle, Image, Label, LinkLabel, PageControl,
    Panel, Parent, Point, Rect, ScrollBox, SpinEdit, TabSheet, TextColor, Ui, Widget, WidgetId,
};
use eostudio::table_icons::table_icon;
use eostudio::thumbs::{ThumbKey, ThumbService, fit_image_height, record_icon};
use eostudio_core::edit::{self, FieldPath, RecordRef};
use eostudio_core::gfx_ids;
use eostudio_core::index::{RefIndex, RefSite, Source};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldRef, FieldType, Role, Schema};
use eostudio_render::effects::record_icon_bitmap;
use eostudio_render::{BitmapRef, BitmapSource, effect_timing};

use crate::bitmap_source::AppBitmapSource;
use crate::documents::DocKey;
use crate::editor::preview::{self, RecordPreview};
use crate::editor::ref_field::{self, RefField};
use crate::msg::{EditorMsg, Msg, RefMsg};

pub(crate) const GROUP_X: i32 = 8;
pub(crate) const GROUP_WIDTH: i32 = 624;
pub const TWO_COLUMN_MIN_WIDTH: i32 = 900;

pub const PREVIEW_HOST_WIDTH: i32 = preview::ITEM_PREVIEW_GROUP_WIDTH + 2 * GROUP_X;
const MIN_RECORD_WIDTH: i32 = 280;
const HEADER_RIGHT_MARGIN: i32 = 8;
const FALLBACK_WIDTH: i32 = 850;
const TAB_CONTENT_WIDTH_DELTA: i32 = 30;
pub(crate) const TAB_MARGIN: i32 = 8;
pub(crate) const TAB_CONTENT_TOP: i32 = 9;
pub(crate) const TAB_BOTTOM: i32 = 4;
pub(crate) const COLUMN_GAP: i32 = 12;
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
const HELP_STRIP_HEIGHT: i32 = 32;
const HELP_COLLAPSED_HEIGHT: i32 = 20;
const SPIN_MIN_WIDTH: i32 = 80;
const SPIN_MAX_WIDTH: i32 = 110;
const CHECKBOX_INPUT_WIDTH: i32 = 17;
/// Floor for the compact preview header stack rule so it still stacks at a
/// 900 px window width and sits beside the Record group at 1100 px (R1 rule).
const PREVIEW_STACK_MIN_WIDTH: i32 = 800;
const GRAPHIC_BUTTON_MIN_WIDTH: i32 = 32;
const GRAPHIC_BUTTON_MAX_WIDTH: i32 = 180;
const GRAPHIC_BUTTON_PADDING: i32 = 12;
const GRAPHIC_BUTTON_HEIGHT: i32 = 40;
const GRAPHIC_ROW_HEIGHT: i32 = 44;
const GRAPHIC_THUMBNAIL_MAX_HEIGHT: u32 = 36;
const NESTED_GRID_HEIGHT: i32 = 140;
const SECTION_TOP: i32 = 22;
const SECTION_BOTTOM: i32 = 8;
const SECTION_COLUMN_MIN_WIDTH: i32 = 620;
/// Header references list: heading, 20 px link rows, 4 rows minimum and
/// 5 rows maximum. It lives inside the Record group and grows with the
/// header's available height instead of pushing the tabs down.
const REFERENCES_HEADING_HEIGHT: i32 = 14;
const REFERENCES_LIST_TOP: i32 = 17;
const REFERENCES_ROW_HEIGHT: i32 = 20;
const REFERENCES_MIN_LIST_HEIGHT: i32 = 84;
const REFERENCES_MAX_LIST_HEIGHT: i32 = 104;
const REFERENCES_MIN_HEIGHT: i32 = REFERENCES_LIST_TOP + REFERENCES_MIN_LIST_HEIGHT;
const REFERENCES_MAX_HEIGHT: i32 = REFERENCES_LIST_TOP + REFERENCES_MAX_LIST_HEIGHT;
const REFERENCES_GAP: i32 = 12;
const REFERENCES_HEADER_Y: i32 = 19;
const REFERENCES_HEADER_PAD_BOTTOM: i32 = 8;
const LINK_WIDTH: i32 = 86;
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
    /// An int field with `widget = "choice"` and `labels`: combo index equals value.
    Choice {
        widget: Handle<ComboBox<Msg>>,
        labels: Vec<String>,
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
    /// Target table for a primitive list element reference column.
    pub ref_table: Option<String>,
    /// A computed, read-only hint column (for example drop chance as a percentage).
    pub computed: Option<ComputedColumn>,
}

/// A generic computed grid column keyed by schema information, never by widget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputedColumn {
    /// The percentage chance represented by a schema field with the `drop_rate` role.
    DropRatePercent { field: String },
    /// Readable summary of a nested list of structs (`3x Wolf Fur, 1x ...`).
    NestedListSummary {
        field: String,
        reference_field: String,
        amount_field: Option<String>,
        target_table: String,
    },
    /// Short non-zero stat requirement summary (`STR 10, INT 5`).
    StatRequirementsSummary,
    /// Number of non-zero prerequisite spell slots.
    RequiredSpellCount,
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
#[derive(Debug, Clone, PartialEq, Eq)]
enum HintKind {
    DropRate,
    TalkRate,
    Choice { labels: Vec<String> },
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
    /// Actual thumbnail image size last set on the button (0,0 before first refresh).
    pub(crate) image_size: Cell<(i32, i32)>,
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
    pub(crate) label: Handle<Label>,
    pub(crate) unit: Option<Handle<Label>>,
    /// Dim encoding range/max-length label shown after the unit.
    pub(crate) range: Option<Handle<Label>>,
    pub(crate) hint: Option<Handle<Label>>,
    /// The "..." smart graphic picker button for a `graphic:<file>` or
    /// `doll_graphic` field.
    pub(crate) picker: Option<Handle<Button<Msg>>>,
    /// Optional action link beside the field (inn "Show on map").
    pub(crate) action_link: Option<Handle<LinkLabel<Msg>>>,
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
pub(crate) struct ListCell {
    path: FieldPath,
    field: Field,
    explanation: Option<Handle<Label>>,
    grid: Handle<Grid<Msg>>,
    buttons: Vec<Handle<Button<Msg>>>,
    summary: Option<Handle<Label>>,
    nested: Vec<NestedCell>,
}

#[derive(Debug, Clone)]
pub(crate) enum TabItem {
    Scalar(ScalarCell),
    List(ListCell),
}

#[derive(Debug, Clone)]
pub(crate) struct SectionLayout {
    pub(crate) caption: String,
    pub(crate) group: Handle<GroupBox>,
    pub(crate) items: Vec<TabItem>,
}

#[derive(Debug, Clone)]
pub(crate) struct UsedBySection {
    pub(crate) panel: Handle<Panel>,
    pub(crate) button: Handle<Button<Msg>>,
    pub(crate) scroll: Handle<ScrollBox>,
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
    pub(crate) count: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct TabLayout {
    pub(crate) caption: String,
    pub(crate) description: String,
    /// `None` for the single no-tab page (classes, inns, skill masters).
    pub(crate) sheet: Option<Handle<TabSheet>>,
    pub(crate) scroll: Handle<ScrollBox>,
    pub(crate) container: Handle<Panel>,
    pub(crate) sections: Vec<SectionLayout>,
    /// Collapsible "Used by" section at the bottom of this page.
    pub(crate) used_by: Option<UsedBySection>,
    /// Used by fixed-height page content (links are laid out once).
    pub(crate) fixed_height: Option<i32>,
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
    pub used_by_expanded: Cell<bool>,
    pub used_by_count: usize,
    /// The header Record panel's "Referenced by (N)" list.
    pub references: ReferencesWidget,
    pub fields: BTreeMap<FieldPath, FieldBinding>,
    /// Field paths in the order their widgets were created (schema order, header first).
    pub field_order: Vec<FieldPath>,
    pub grids: BTreeMap<FieldPath, GridBinding>,
    /// The "..." or inline graphic button for each `graphic:<file>` or
    /// `doll_graphic` field.
    pub gfx_picker_buttons: BTreeMap<FieldPath, Handle<Button<Msg>>>,
    /// Inline thumbnail/label button state for `graphic:<file>` fields.
    pub(crate) gfx_fields: BTreeMap<FieldPath, GfxFieldBinding>,
    /// NPC, item or spell preview panel when the table has one.
    pub preview: Option<RecordPreview>,
    /// Shared bitmap source for synchronous graphic-field thumbnails.
    pub(crate) bitmaps: Option<AppBitmapSource>,
    pub active_tab: usize,
    /// The text currently shown in the description pane (exposed for tests).
    pub help_title: RefCell<String>,
    pub help_body: RefCell<String>,
    width: Cell<i32>,
    preview_height: i32,
    header_layout: HeaderLayout,
    pub(crate) tab_layouts: Vec<TabLayout>,
    pub(crate) hints: BTreeMap<FieldPath, HintBinding>,
    pub(crate) field_meta: BTreeMap<FieldPath, FieldMeta>,
    pub(crate) field_tabs: BTreeMap<FieldPath, usize>,
    pub(crate) skill_master: Option<crate::editor::skill_master::SkillMasterUi>,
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

    /// The scroll box of a named tab, for tests and navigation.
    pub fn tab_scroll(&self, caption: &str) -> Option<Handle<ScrollBox>> {
        self.tab_layouts
            .iter()
            .find(|tab| tab.caption == caption)
            .map(|tab| tab.scroll)
    }

    /// The live hint/note label bound to a field (drop chance, boss choice note).
    pub fn hint_label(&self, path: &FieldPath) -> Option<Handle<Label>> {
        self.hints.get(path).map(|hint| hint.label)
    }

    /// The dim encoding range/max-length label bound to a field, if it has one.
    pub(crate) fn range_label(&self, path: &FieldPath) -> Option<Handle<Label>> {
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
        None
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
            for section in &tab.sections {
                let Some(group_rect) = ui.widget_rect(section.group) else {
                    continue;
                };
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
                for (index, item) in section.items.iter().enumerate() {
                    match item {
                        TabItem::Scalar(cell) => audit_scalar_cell(
                            ui,
                            group_rect,
                            margin,
                            &format!("{} / {} field {index}", tab.caption, section.caption),
                            cell,
                            &self.fields,
                            &mut violations,
                        ),
                        TabItem::List(cell) => audit_list_cell(
                            ui,
                            group_rect,
                            margin,
                            &format!("{} / {}", tab.caption, section.caption),
                            index,
                            cell,
                            &mut violations,
                        ),
                    }
                }
            }
        }
        for tab in &self.tab_layouts {
            let Some(used_by) = &tab.used_by else {
                continue;
            };
            let Some(panel_rect) = ui.widget_rect(used_by.panel) else {
                continue;
            };
            audit_control(
                ui,
                panel_rect,
                margin,
                "Used by",
                "toggle",
                used_by.button,
                &mut violations,
            );
            if self.used_by_expanded.get() {
                audit_control(
                    ui,
                    panel_rect,
                    margin,
                    "Used by",
                    "list",
                    used_by.scroll,
                    &mut violations,
                );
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

pub(crate) fn field_label(field: &Field) -> String {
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

/// Field help with the encoding limit appended for the widget tooltip:
/// `Range 0–64008` for integers, `Max length 24` for strings.
fn field_help_with_encoding(help: &str, field: &Field) -> String {
    let limit = match &field.ty {
        FieldType::Int { min, max } => Some(format!("Range {min}\u{2013}{max}")),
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

/// Abbreviates a very large bound for the dim inline range label
/// (`4097152080` -> `4.1B`). Small bounds such as `64008` stay exact.
pub(crate) fn compact_range_bound(value: i64) -> String {
    let abs = value.unsigned_abs();
    let (divisor, suffix) = if abs >= 1_000_000_000 {
        (1_000_000_000.0, "B")
    } else if abs >= 1_000_000 {
        (1_000_000.0, "M")
    } else {
        return value.to_string();
    };
    let scaled = format!("{:.1}", value as f64 / divisor);
    let trimmed = scaled.strip_suffix(".0").unwrap_or(&scaled);
    format!("{trimmed}{suffix}")
}

fn field_range_label(field: &Field) -> Option<String> {
    match &field.ty {
        FieldType::Int { min, max } => Some(format!(
            "{}\u{2013}{}",
            compact_range_bound(*min),
            compact_range_bound(*max)
        )),
        FieldType::String { max_length } => Some(format!("max {max_length}")),
        _ => None,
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
        .any(|role| matches!(role, Role::Graphic(Some(_)) | Role::DollGraphic))
}

/// Fixed compact width for a numeric spin/text box, sized by the field range
/// (`~80-110 px`). Text/ref/combo inputs keep growing instead.
pub(crate) fn compact_spin_width(field: &Field) -> i32 {
    spin_width_for_field(field)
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

fn table_has_no_tabs(table: &str) -> bool {
    matches!(table, "classes" | "inns" | "skill_masters")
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

fn hint_kind(schema_table: &str, field: &Field) -> Option<HintKind> {
    if field_has_choice_widget(field) {
        Some(HintKind::Choice {
            labels: field.hints.labels.clone(),
        })
    } else if field.role(&Role::DropRate) {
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

fn compute_hint(kind: &HintKind, value: Option<&Value>) -> Option<FieldHint> {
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
            ScrollBox::new().align(Align::Client).bounds(0, 0, 640, 200),
        );
        (None, scroll)
    };
    let container = ui.add(scroll, Panel::new().bounds(0, 0, GROUP_WIDTH, 48));
    let index = editor.tab_layouts.len();
    editor.tab_layouts.push(TabLayout {
        caption: caption.to_owned(),
        description,
        sheet,
        scroll,
        container,
        sections: Vec::new(),
        used_by: None,
        fixed_height: None,
    });
    index
}

pub(crate) fn add_section(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    page_index: usize,
    caption: &str,
) -> usize {
    let container = editor.tab_layouts[page_index].container;
    let group = ui.add(
        container,
        GroupBox::new(caption.to_owned()).bounds(0, 0, GROUP_WIDTH, 48),
    );
    let section_index = editor.tab_layouts[page_index].sections.len();
    editor.tab_layouts[page_index].sections.push(SectionLayout {
        caption: caption.to_owned(),
        group,
        items: Vec::new(),
    });
    section_index
}

pub(crate) fn bind_field(editor: &mut RecordEditor, path: FieldPath, binding: FieldBinding) {
    if !editor.fields.contains_key(&path) {
        editor.field_order.push(path.clone());
    }
    editor.fields.insert(path, binding);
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
    _base_path: &FieldPath,
    path: FieldPath,
    field: &Field,
    record: &Record,
) -> ScalarCell {
    let label_text = format!("{}:", field_label(field));
    let raw_help = field_help(field);
    let help = field_help_with_encoding(&raw_help, field);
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
            if schema_table == "classes" && field.name == "stat_group" {
                let (labels, selected) = stat_group_choices(project, number);
                let mut combo = ComboBox::new()
                    .style(ComboStyle::DropDownList)
                    .items(labels.clone())
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |row| {
                            Msg::Editor(EditorMsg::Int {
                                doc: doc.clone(),
                                path: path.clone(),
                                value: row.map(|row| row as i64).unwrap_or(0),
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
                    FieldBinding::Choice { widget, labels },
                );
            } else if field_has_choice_widget(field) {
                let labels = field.hints.labels.clone();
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
                    .hint(help.clone())
                    .on_change({
                        let doc = doc_key.clone();
                        let path = path.clone();
                        move |row| {
                            Msg::Editor(EditorMsg::Int {
                                doc: doc.clone(),
                                path: path.clone(),
                                value: row.map(|row| row as i64).unwrap_or(0),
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
                    FieldBinding::Choice { widget, labels },
                );
            } else if field_has_checkbox_widget(field) {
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
            if field_has_gfx_picker(field) {
                if let Some(gfx_file) = field_graphic_file(field) {
                    let button = ui.add(
                        group,
                        Button::new("")
                            .hint("Choose a graphic")
                            .on_click(Msg::Editor(EditorMsg::OpenGfxPicker {
                                doc: doc_key.clone(),
                                path: path.clone(),
                            }))
                            .bounds(0, 0, GRAPHIC_BUTTON_MIN_WIDTH, GRAPHIC_BUTTON_HEIGHT),
                    );
                    editor.gfx_picker_buttons.insert(path.clone(), button);
                    editor.gfx_fields.insert(
                        path.clone(),
                        GfxFieldBinding {
                            button,
                            gfx_file: gfx_file.to_owned(),
                            image_size: Cell::new((0, 0)),
                        },
                    );
                    picker = Some(button);
                } else {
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

    let range = field_range_label(field).map(|text| {
        let hint = match &field.ty {
            FieldType::Int { min, max } => format!("Range {min}\u{2013}{max}"),
            FieldType::String { max_length } => format!("Max length {max_length}"),
            _ => String::new(),
        };
        ui.add(
            group,
            Label::new(text)
                .show_accel_char(false)
                .text_color(ColorRole::GrayText)
                .hint(hint)
                .bounds(FIELD_X, 0, INPUT_MAX_WIDTH, 14),
        )
    });

    let action_link = if schema_table == "inns" && field.name.ends_with("_map") {
        let prefix = field.name.trim_end_matches("_map");
        let x_path = FieldPath::default().field(&format!("{prefix}_x"));
        let y_path = FieldPath::default().field(&format!("{prefix}_y"));
        Some(
            ui.add(
                group,
                LinkLabel::new("Show on map")
                    .bounds(0, 0, LINK_WIDTH, 15)
                    .on_click(Msg::Editor(EditorMsg::ShowOnMap {
                        doc: doc_key.clone(),
                        map_path: path.clone(),
                        x_path,
                        y_path,
                    })),
            ),
        )
    } else {
        None
    };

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
            help: raw_help,
        },
    );
    ScalarCell {
        path,
        field: field.clone(),
        label,
        unit: unit_label,
        range,
        hint: hint_handle,
        picker,
        action_link,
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
    let (columns, item_fields) = columns_for_item(field, item);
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
                        computed: Some(ComputedColumn::NestedListSummary {
                            field: field.name.clone(),
                            reference_field,
                            amount_field,
                            target_table,
                        }),
                    });
                    continue;
                }
                columns.push(GridColumnSpec {
                    field: Some(field.clone()),
                    label: field_label(field),
                    ty: field.ty.clone(),
                    reference: field.reference.is_some(),
                    ref_table: None,
                    computed: None,
                });
            }
            if let Some(rate_field) = drop_rate_field(&item_fields) {
                columns.push(GridColumnSpec {
                    field: None,
                    label: "Chance".to_owned(),
                    ty: FieldType::String { max_length: 32 },
                    reference: false,
                    ref_table: None,
                    computed: Some(ComputedColumn::DropRatePercent {
                        field: rate_field.name.clone(),
                    }),
                });
            }
            (columns, item_fields)
        }
        other => {
            let ref_table = match &list_field.element_reference {
                Some(FieldRef::Table(table)) => Some(table.clone()),
                _ => None,
            };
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
                    computed: None,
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
        .find(|field| matches!(field.reference, Some(FieldRef::Table(_))))?;
    let FieldRef::Table(table) = reference_field.reference.as_ref()? else {
        return None;
    };
    let amount_field = fields
        .iter()
        .find(|field| field.name == "amount" || field.name.contains("amount"))
        .filter(|field| matches!(field.ty, FieldType::Int { .. }))
        .map(|field| field.name.clone());
    Some((reference_field.name.clone(), amount_field, table.clone()))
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
            .align(Align::Bottom)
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
            .hint("Collapse or expand help")
            .bounds(FALLBACK_WIDTH - 28, 2, 18, 16)
            .on_click(Msg::Editor(EditorMsg::ToggleHelp {
                doc: doc_key.clone(),
            })),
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
    let references = build_references_list(
        ui,
        identity,
        project,
        refs,
        &target.table,
        &target.key,
        thumbs,
    );
    let pages = if table_has_no_tabs(&target.table) {
        None
    } else {
        Some(ui.add(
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
        ))
    };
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
        help_pane,
        help_background,
        help_title_label,
        help_body_label,
        help_toggle,
        help_expanded: Cell::new(true),
        help_height: Cell::new(HELP_STRIP_HEIGHT),
        used_by_expanded: Cell::new(false),
        used_by_count: references.count,
        references,
        fields: BTreeMap::new(),
        field_order: Vec::new(),
        grids: BTreeMap::new(),
        gfx_picker_buttons: BTreeMap::new(),
        gfx_fields: BTreeMap::new(),
        preview: None,
        bitmaps: bitmaps.cloned(),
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
        skill_master: None,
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
                );
                editor.header_layout.cells.push(cell);
            }

            if target.table == "skill_masters" {
                let description = schema
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("General fields for {}.", schema.table));
                let page_index =
                    create_page(ui, doc_key, &mut editor, "General", description, true);
                crate::editor::skill_master::build(
                    ui,
                    &mut editor,
                    doc_key,
                    project,
                    &schema,
                    &record,
                    page_index,
                );
            } else {
                let table_no_tabs = table_has_no_tabs(&schema.table);
                let mut scalar_pages: Vec<PageSpec> = Vec::new();
                let mut list_pages: Vec<PageSpec> = Vec::new();
                for field in &ordered {
                    if hidden_field(field, false) || tab_is_header(field) {
                        continue;
                    }
                    if matches!(field.ty, FieldType::List { .. }) && !table_no_tabs {
                        let caption = field_tab_caption(field);
                        let description = field
                            .hints
                            .help
                            .clone()
                            .or_else(|| schema.description.clone())
                            .unwrap_or_default();
                        list_pages.push(PageSpec {
                            caption,
                            description,
                            scalar_tab: false,
                            sections: vec![SectionSpec {
                                caption: String::new(),
                                fields: vec![field.clone()],
                            }],
                        });
                    } else {
                        let caption = if table_no_tabs {
                            "General".to_owned()
                        } else {
                            scalar_tab_caption(field)
                        };
                        let section_caption = field_section_caption(field);
                        let description = schema
                            .description
                            .clone()
                            .unwrap_or_else(|| format!("{caption} fields for {}.", schema.table));
                        if let Some(page) =
                            scalar_pages.iter_mut().find(|page| page.caption == caption)
                        {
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
                            scalar_pages.push(PageSpec {
                                caption,
                                description,
                                scalar_tab: true,
                                sections: vec![SectionSpec {
                                    caption: section_caption,
                                    fields: vec![field.clone()],
                                }],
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
                    for section_spec in spec.sections {
                        let section_index =
                            add_section(ui, &mut editor, page_index, &section_spec.caption);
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
            let page_index = create_page(ui, doc_key, &mut editor, &caption, description, false);
            let section_index = add_section(ui, &mut editor, page_index, "");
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
    if let Some(first) = editor.tab_layouts.first() {
        editor.scroll = first.scroll;
    }
    refresh_record_editor(ui, &editor, project, thumbs);
    layout_editor(ui, &mut editor, FALLBACK_WIDTH);
    editor
}

/// Collapses or expands the compact bottom help strip.
pub fn toggle_help(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    editor.help_expanded.set(!editor.help_expanded.get());
    let width = editor.width.get();
    layout_editor(ui, editor, width);
}

/// Flips the bottom "Used by" section and reflows the editor.
pub fn toggle_used_by(ui: &mut Ui<Msg>, editor: &mut RecordEditor) {
    let expanded = !editor.used_by_expanded.get();
    editor.used_by_expanded.set(expanded);
    update_used_by_panels(ui, editor);
    let width = editor.width.get();
    layout_editor(ui, editor, width);
}

fn update_used_by_panels(ui: &mut Ui<Msg>, editor: &RecordEditor) {
    let expanded = editor.used_by_expanded.get();
    let arrow = if expanded { "-" } else { "+" };
    let caption = format!("Used by ({}) {arrow}", editor.used_by_count);
    for tab in &editor.tab_layouts {
        let Some(used_by) = &tab.used_by else {
            continue;
        };
        ui[used_by.button].set_caption(caption.clone());
        ui[used_by.scroll].set_visible(expanded);
    }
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
    if editor.gfx_fields.contains_key(&cell.path) {
        GRAPHIC_BUTTON_HEIGHT
    } else {
        21
    }
}

fn cell_row_height(editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    if editor.gfx_fields.contains_key(&cell.path) {
        GRAPHIC_ROW_HEIGHT
    } else {
        ROW_HEIGHT
    }
}

/// Row heights and the bottom offset of each row's tallest control.
fn cell_row_metrics(editor: &RecordEditor, cells: &[ScalarCell], cols: usize) -> Vec<(i32, i32)> {
    let cols = cols.max(1);
    let rows = cells.len().div_ceil(cols);
    let mut metrics: Vec<(i32, i32)> = (0..rows).map(|_| (ROW_HEIGHT, 21)).collect();
    for (index, cell) in cells.iter().enumerate() {
        let row = index / cols;
        let height = cell_row_height(editor, cell);
        if editor.gfx_fields.contains_key(&cell.path) {
            let bottom = GRAPHIC_BUTTON_HEIGHT + (GRAPHIC_ROW_HEIGHT - GRAPHIC_BUTTON_HEIGHT) / 2;
            metrics[row] = (height.max(GRAPHIC_ROW_HEIGHT), bottom.max(metrics[row].1));
        } else {
            metrics[row].0 = metrics[row].0.max(height);
        }
    }
    metrics
}

fn scalar_range_width(ui: &Ui<Msg>, cell: &ScalarCell) -> i32 {
    cell.range
        .map(|handle| ui.text_size(ui[handle].caption(), false).width + 2)
        .unwrap_or(0)
}

fn cell_trailing_width(ui: &Ui<Msg>, editor: &RecordEditor, cell: &ScalarCell) -> i32 {
    let mut width = 0;
    if cell.picker.is_some() {
        width += 4 + graphic_button_width(editor, cell);
    }
    if cell.action_link.is_some() {
        width += 4 + LINK_WIDTH;
    }
    if cell.unit.is_some() {
        width += 4 + UNIT_WIDTH;
    }
    if cell.range.is_some() {
        width += 4 + scalar_range_width(ui, cell);
    }
    if cell.hint.is_some() {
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
        _ => MIN_INPUT_WIDTH,
    }
}

/// Width of a compact left-aligned "Used by (N) +/-" toggle button.
pub(crate) fn used_by_button_width(ui: &Ui<Msg>, button: Handle<Button<Msg>>) -> i32 {
    let caption = ui[button].caption();
    (ui.text_size(caption, false).width + 24).clamp(76, 150)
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
    let stack_threshold =
        (preview_w + MIN_RECORD_WIDTH + HEADER_RIGHT_MARGIN).max(PREVIEW_STACK_MIN_WIDTH);
    let stacked = preview_h > 0 && width < stack_threshold;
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
    let inner_identity_w = (identity_w - 2 * TAB_MARGIN).max(1);
    let header_required = header_cells
        .iter()
        .map(|cell| {
            header_label_width
                + FIELD_GAP
                + cell_natural_input_width(editor, cell)
                + cell_trailing_width(ui, editor, cell)
        })
        .max()
        .unwrap_or(0);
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
    // fields still fit in one column; otherwise stack it under them inside the
    // Record panel.
    let preferred_ref_w = (identity_w * 28 / 100)
        .clamp(200, 320)
        .min(inner_identity_w);
    let fields_width_side = inner_identity_w - REFERENCES_GAP - preferred_ref_w;
    let references_side = if header_cells.is_empty() {
        inner_identity_w >= 260
    } else {
        inner_identity_w >= 360 && preferred_ref_w >= 180 && fields_width_side >= header_required
    };
    let (fields_width, refs_x, refs_w) = if references_side {
        (
            fields_width_side.max(1),
            TAB_MARGIN + fields_width_side + REFERENCES_GAP,
            (inner_identity_w - fields_width_side - REFERENCES_GAP).max(1),
        )
    } else {
        (inner_identity_w, TAB_MARGIN, inner_identity_w)
    };
    let header_available = fields_width.max(1);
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
    let header_metrics = cell_row_metrics(editor, &header_cells, header_cols);
    let mut header_tops = Vec::with_capacity(header_metrics.len());
    let mut cursor_y = fields_y;
    for &(height, _) in &header_metrics {
        header_tops.push(cursor_y);
        cursor_y += height;
    }
    for (index, cell) in header_cells.iter().enumerate() {
        let col = index % header_cols;
        let row = index / header_cols;
        let x = TAB_MARGIN + col as i32 * (cell_w + HEADER_COLUMN_GAP);
        let y = header_tops.get(row).copied().unwrap_or(fields_y);
        let row_height = header_metrics
            .get(row)
            .map(|(height, _)| *height)
            .unwrap_or(ROW_HEIGHT);
        layout_scalar_at(
            ui,
            editor,
            cell,
            x,
            y,
            cell_w,
            header_label_width,
            row_height,
        );
    }
    let fields_bottom = match (header_tops.last(), header_metrics.last()) {
        (Some(top), Some((_, bottom))) => top + bottom,
        _ => fields_y + 21,
    };
    let fields_required_height = fields_bottom + pad_bottom;
    let (identity_height, refs_y_abs) = if references_side {
        let refs_required =
            REFERENCES_HEADER_Y + REFERENCES_MIN_HEIGHT + REFERENCES_HEADER_PAD_BOTTOM;
        (
            fields_required_height.max(refs_required),
            REFERENCES_HEADER_Y,
        )
    } else {
        let refs_top = fields_bottom + 4;
        let refs_required = refs_top + REFERENCES_MIN_HEIGHT + REFERENCES_HEADER_PAD_BOTTOM;
        (fields_required_height.max(refs_required), refs_top)
    };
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
    let refs_available_height = group_height - refs_y_abs - REFERENCES_HEADER_PAD_BOTTOM;
    let refs_panel_height = fit_references_height(refs_available_height);
    layout_references_list(
        ui,
        &editor.references,
        refs_x,
        refs_y_abs,
        refs_w,
        refs_panel_height,
    );

    update_used_by_panels(ui, editor);
    let help_height = if editor.help_expanded.get() {
        HELP_STRIP_HEIGHT
    } else {
        HELP_COLLAPSED_HEIGHT
    };
    editor.help_height.set(help_height);
    ui[editor.help_pane].set_bounds(0, 0, width, help_height);
    let content_width = (width - TAB_CONTENT_WIDTH_DELTA).max(120);
    let cols = if width >= TWO_COLUMN_MIN_WIDTH { 3 } else { 1 };
    // The visible tab page's scroll box sets the height budget for list tabs.
    // When this runs before the first layout, fall back to the root panel size.
    let tab_strip = if editor.pages.is_some() { 28 } else { 0 };
    let max_tab_height = ui
        .widget_rect(editor.root)
        .filter(|rect| rect.height > 80)
        .map(|rect| (rect.height - header_height - help_height - tab_strip - 4).max(60))
        .or_else(|| {
            editor
                .tab_layouts
                .get(editor.active_tab)
                .and_then(|tab| ui.widget_rect(tab.scroll))
                .filter(|rect| rect.height > 40)
                .map(|rect| rect.height - 4)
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
    if editor.skill_master.is_some() {
        crate::editor::skill_master::layout(ui, editor, content_width, max_tab_height);
        return;
    }
    let Some(tab) = editor.tab_layouts.get(index).cloned() else {
        return;
    };
    let available = (content_width - 2 * TAB_MARGIN).max(1);
    if let Some(height) = tab.fixed_height {
        let mut y = TAB_CONTENT_TOP;
        for section in &tab.sections {
            let mut section_height = 0;
            for item in &section.items {
                match item {
                    TabItem::Scalar(cell) => {
                        let row_height = cell_row_height(editor, cell);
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
        return;
    }

    let page_cols: usize = if tab.sections.len() <= 1 {
        1
    } else if available >= SECTION_COLUMN_MIN_WIDTH {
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
            col_y[col] = y + height + 8;
        }
        sections_bottom = col_y.iter().copied().max().unwrap_or(60).saturating_sub(8);
    }
    let footer_y = sections_bottom + if single_list_fill { 0 } else { 4 };
    let height = (footer_y + footer_height + if single_list_fill { 0 } else { TAB_BOTTOM }).max(60);
    ui[tab.container].set_bounds(0, 0, content_width, height);
}

pub(crate) fn layout_section(
    ui: &mut Ui<Msg>,
    editor: &mut RecordEditor,
    section: &SectionLayout,
    width: i32,
    max_scalar_cols: i32,
    fill_height: Option<i32>,
) -> i32 {
    let top = if section.caption.is_empty() {
        TAB_CONTENT_TOP
    } else {
        SECTION_TOP
    };
    let inner_width = (width - 2 * FIELD_X).max(1);
    let mut scalars = Vec::new();
    let mut lists = Vec::new();
    for item in &section.items {
        match item {
            TabItem::Scalar(cell) => scalars.push(cell.clone()),
            TabItem::List(cell) => lists.push(cell.clone()),
        }
    }
    let mut y = top;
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
        let cell_w = ((inner_width - COLUMN_GAP * (cols - 1)) / cols).max(1);
        let metrics = cell_row_metrics(editor, &scalars, cols as usize);
        let mut row_tops = Vec::with_capacity(metrics.len());
        let mut row_cursor = y;
        for &(height, _) in &metrics {
            row_tops.push(row_cursor);
            row_cursor += height;
        }
        for (index, cell) in scalars.iter().enumerate() {
            let col = (index as i32) % cols;
            let row = (index as i32 / cols) as usize;
            let x = FIELD_X + col * (cell_w + COLUMN_GAP);
            let cell_y = row_tops.get(row).copied().unwrap_or(y);
            let row_height = metrics
                .get(row)
                .map(|(height, _)| *height)
                .unwrap_or(ROW_HEIGHT);
            layout_scalar_at(ui, editor, cell, x, cell_y, cell_w, label_width, row_height);
        }
        y = match (row_tops.last(), metrics.last()) {
            (Some(top), Some((_, bottom))) => top + bottom,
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
        y = layout_list_cell(ui, cell, FIELD_X, y, inner_width, fill);
        if list_index + 1 < lists.len() {
            y += 8;
        }
    }
    let bottom = if section.caption.is_empty() && fill_height.is_some() {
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
    let trailing_width = cell_trailing_width(ui, editor, cell);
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
            // Numeric boxes keep a fixed compact width sized by their range.
            input_width = natural;
        }
        Some(FieldBinding::Bool { .. }) | Some(FieldBinding::Checkbox { .. }) => {
            input_width = CHECKBOX_INPUT_WIDTH.min(available.max(1));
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
        trailing_x += 4;
        ui[picker].set_bounds(trailing_x, y + picker_dy, picker_width, picker_height);
        trailing_x += picker_width;
    }
    if let Some(link) = cell.action_link {
        trailing_x += 4;
        ui[link].set_bounds(trailing_x, y + trailing_dy, LINK_WIDTH, 15);
        trailing_x += LINK_WIDTH;
    }
    if let Some(unit) = cell.unit {
        trailing_x += 4;
        ui[unit].set_bounds(trailing_x, y + trailing_dy, UNIT_WIDTH, 14);
        trailing_x += UNIT_WIDTH;
    }
    if let Some(range) = cell.range {
        trailing_x += 4;
        let width = scalar_range_width(ui, cell);
        ui[range].set_bounds(trailing_x, y + trailing_dy, width, 14);
        trailing_x += width;
    }
    if let Some(hint) = cell.hint {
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
    let mut cursor = y;
    if let Some(explanation) = cell.explanation {
        let text = ui[explanation].caption().to_owned();
        let height = wrapped_label_height(ui, &text, width);
        ui[explanation].set_bounds(x, cursor, width, height);
        cursor += height + 1;
    }
    let has_buttons = !cell.buttons.is_empty();
    let side_by_side = !cell.nested.is_empty() && max_height.is_some() && width >= 620;
    let summary_height = if cell.summary.is_some() { 15 } else { 0 };
    let horizontal_buttons = has_buttons
        && !side_by_side
        && max_height.is_some_and(|height| {
            cursor + buttons_height(cell.buttons.len()) + summary_height + 8 > height
        });
    let left_total = ((width - COLUMN_GAP) * 55 / 100).max(300);
    let grid_width = if side_by_side {
        if has_buttons {
            (left_total - BUTTON_COLUMN).max(1)
        } else {
            left_total
        }
    } else if has_buttons && !horizontal_buttons {
        (width - BUTTON_COLUMN).max(1)
    } else {
        width
    };
    let nested_available = if side_by_side {
        (width - left_total - COLUMN_GAP).max(120)
    } else if has_buttons && !horizontal_buttons {
        grid_width
    } else {
        width
    };
    let nested_total: i32 = if side_by_side {
        0
    } else {
        cell.nested
            .iter()
            .map(|nested| nested_cell_height(ui, nested, nested_available) + 6)
            .sum()
    };
    let rows = ui[cell.grid].rows();
    let grid_height = if let Some(max_height) = max_height {
        if side_by_side {
            (max_height - cursor - TAB_BOTTOM - 2).max(80)
        } else {
            let reserve = summary_height
                + nested_total
                + 1
                + 4
                + TAB_BOTTOM
                + if horizontal_buttons { 21 + 2 } else { 0 };
            // A filled single-list tab keeps room for its rows instead of
            // collapsing to the grid header when the tab is short.
            (max_height - cursor - reserve).max(grid_height_for_rows(rows))
        }
    } else {
        grid_height_for_rows(rows)
    };
    let grid_y = cursor;
    ui[cell.grid].set_bounds(x, grid_y, grid_width, grid_height);
    if has_buttons && !horizontal_buttons {
        layout_buttons(ui, &cell.buttons, x + grid_width + BUTTON_GAP, grid_y);
    }
    let mut left_cursor = grid_y + grid_height + 1;
    if let Some(summary) = cell.summary {
        ui[summary].set_bounds(x, left_cursor, grid_width, 14);
        left_cursor += 15;
    }
    let right_bottom = if has_buttons && !horizontal_buttons {
        grid_y + buttons_height(cell.buttons.len())
    } else {
        grid_y
    };
    cursor = left_cursor.max(right_bottom);
    if horizontal_buttons {
        cursor += 2;
        layout_buttons_horizontal(ui, &cell.buttons, x, cursor);
        cursor += 21;
    }
    if side_by_side {
        let nested_x = x + left_total + COLUMN_GAP;
        let mut nested_cursor = grid_y;
        for nested in &cell.nested {
            let heading = ui[nested.label].caption().to_owned();
            let heading_height = wrapped_label_height(ui, &heading, nested_available).max(16);
            ui[nested.label].set_bounds(nested_x, nested_cursor, nested_available, heading_height);
            nested_cursor += heading_height + 1;
            if let Some(explanation) = nested.explanation {
                let text = ui[explanation].caption().to_owned();
                let height = wrapped_label_height(ui, &text, nested_available);
                ui[explanation].set_bounds(nested_x, nested_cursor, nested_available, height);
                nested_cursor += height + 1;
            }
            let nested_buttons = !nested.buttons.is_empty();
            let nested_width = if nested_buttons {
                (nested_available - BUTTON_COLUMN).max(1)
            } else {
                nested_available
            };
            let rows = ui[nested.grid].rows();
            let max_available = max_height
                .map(|height| (height - nested_cursor - 4).max(56))
                .unwrap_or(NESTED_GRID_HEIGHT);
            let nested_height = (((rows as i32) + 1) * 24 + 4)
                .clamp(56, NESTED_GRID_HEIGHT)
                .min(max_available);
            let nested_y = nested_cursor;
            ui[nested.grid].set_bounds(nested_x, nested_y, nested_width, nested_height);
            if nested_buttons {
                layout_buttons(
                    ui,
                    &nested.buttons,
                    nested_x + nested_width + BUTTON_GAP,
                    nested_y,
                );
            }
            let mut left = nested_y + nested_height + 1;
            if let Some(summary) = nested.summary {
                ui[summary].set_bounds(nested_x, left, nested_width, 14);
                left += 15;
            }
            let right = if nested_buttons {
                nested_y + buttons_height(nested.buttons.len())
            } else {
                nested_y
            };
            nested_cursor = left.max(right);
            let _ = &nested.field_name;
        }
        return cursor.max(nested_cursor);
    }
    if !cell.nested.is_empty() {
        cursor += 6;
    }
    // Nested lists stay to the left of the outer button column so the hint
    // text, heading and grid can never be painted under Add/Remove/Up/Down.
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
        tab.sections.iter().any(|section| {
            section
                .items
                .iter()
                .any(|item| matches!(item, TabItem::List(_)))
        })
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
    if let Some(pages) = editor.pages {
        if ui[pages].active_page() != index {
            ui[pages].set_active_page(index);
        }
        let sheets: Vec<Handle<TabSheet>> = editor
            .tab_layouts
            .iter()
            .filter_map(|tab| tab.sheet)
            .collect();
        for (i, sheet) in sheets.into_iter().enumerate() {
            ui[sheet].set_visible(i == index);
        }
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

/// Fits a references panel into the height its container has available:
/// about four rows minimum, five rows maximum, growing in between.
pub(crate) fn fit_references_height(available: i32) -> i32 {
    available.clamp(REFERENCES_MIN_HEIGHT, REFERENCES_MAX_HEIGHT)
}

/// Adds the reusable "Referenced by (N)" panel to `parent`. It contains a
/// heading, a fixed-height scrollable list of icon + name links, and a dim
/// "Not referenced" label when there are no references. Call
/// [`layout_references_list`] whenever the parent reflows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_references_list(
    ui: &mut Ui<Msg>,
    parent: impl Into<Parent> + Copy,
    project: &Project,
    refs: &RefIndex,
    table: &str,
    key: &Key,
    thumbs: Option<&ThumbService>,
) -> ReferencesWidget {
    let sites = refs.refs_to(table, key);
    let count = sites.len();
    let panel = ui.add(
        parent,
        Panel::new()
            .bevel_outer(Bevel::None)
            .bounds(0, 0, 240, REFERENCES_MIN_HEIGHT),
    );
    let heading = ui.add(
        panel,
        Label::new(format!("Referenced by ({count})"))
            .show_accel_char(false)
            .bounds(0, 0, 240, REFERENCES_HEADING_HEIGHT),
    );
    let scroll = ui.add(
        panel,
        ScrollBox::new().visible(count > 0).bounds(
            0,
            REFERENCES_LIST_TOP,
            240,
            REFERENCES_MIN_LIST_HEIGHT,
        ),
    );
    let empty = ui.add(
        panel,
        Label::new("Not referenced")
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(4, REFERENCES_LIST_TOP + 2, 232, 14)
            .visible(count == 0),
    );
    let mut links = Vec::with_capacity(count);
    let mut captions = Vec::with_capacity(count);
    let mut icon_keys = Vec::new();
    for (row, site) in sites.iter().enumerate() {
        let caption = format_source_site(project, site);
        let (image, icon_key) = reference_site_icon(project, site, thumbs);
        let link = ui.add(
            scroll,
            LinkLabel::new(caption.clone())
                .image(image)
                .hint(caption.clone())
                .bounds(4, 4 + row as i32 * REFERENCES_ROW_HEIGHT, 10, 15)
                .on_click(Msg::Editor(EditorMsg::OpenSource {
                    source: site.source.clone(),
                })),
        );
        links.push(link);
        captions.push(caption);
        if let Some(key) = icon_key {
            icon_keys.push((link, key));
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
        count,
    }
}

fn reference_site_table(site: &RefSite) -> &str {
    match &site.source {
        Source::Record { table, .. } => table.as_str(),
        Source::Attached { owner_table, .. } => owner_table.as_str(),
        Source::Map { .. } => "maps",
        Source::Quest { .. } => "quests",
    }
}

fn reference_site_icon(
    project: &Project,
    site: &RefSite,
    thumbs: Option<&ThumbService>,
) -> (Image, Option<ThumbKey>) {
    let table = reference_site_table(site);
    let (record_table, record_key) = match &site.source {
        Source::Record { table, key } => (Some(table.as_str()), Some(key)),
        Source::Attached {
            owner_table,
            owner_key,
            ..
        } => (Some(owner_table.as_str()), Some(owner_key)),
        Source::Map { .. } | Source::Quest { .. } => (None, None),
    };
    let icon_key = record_table.and_then(|table| {
        let key = record_key?;
        let record = project
            .tables
            .get(table)
            .and_then(|records| records.get(key))?;
        record_icon(project, table, record)
    });
    let fallback = table_icon(table);
    let image = match (&icon_key, thumbs) {
        (Some(key), Some(service)) => service
            .request(key.clone())
            .unwrap_or_else(|| fallback.clone()),
        _ => fallback,
    };
    (image, icon_key)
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
    let height = height.max(REFERENCES_MIN_HEIGHT);
    ui[widget.panel].set_bounds(x, y, width, height);
    ui[widget.heading].set_bounds(0, 0, width, REFERENCES_HEADING_HEIGHT);
    let list_height = (height - REFERENCES_LIST_TOP).max(0);
    ui[widget.scroll].set_bounds(0, REFERENCES_LIST_TOP, width, list_height);
    ui[widget.empty].set_bounds(4, REFERENCES_LIST_TOP + 2, (width - 8).max(20), 14);
    // Leave room for the icon, its gap, link padding and the vertical scroll
    // bar so long captions are ellipsised instead of causing horizontal scroll.
    let max_caption_width = (width - 48).max(20);
    for (index, link) in widget.links.iter().enumerate() {
        let caption = widget
            .captions
            .get(index)
            .map(|full| truncate_to_width(ui, full, max_caption_width))
            .unwrap_or_default();
        if ui[*link].caption() != caption {
            ui[*link].set_caption(caption);
        }
        ui[*link].set_bounds(4, 4 + index as i32 * REFERENCES_ROW_HEIGHT, 10, 15);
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
    refresh_gfx_fields(ui, editor, project, thumbs, None);
    for grid in editor.grids.values() {
        refresh_grid(ui, &editor.target, project, grid, thumbs);
    }
    for (path, hint) in &editor.hints {
        refresh_hint(ui, project, &editor.target, path, hint);
    }
    crate::editor::skill_master::refresh_ui(ui, editor, project);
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
    if editor.gfx_fields.contains_key(path) {
        refresh_gfx_fields(ui, editor, project, thumbs, Some(path));
    }
    if let Some(hint) = editor.hints.get(path) {
        refresh_hint(ui, project, &editor.target, path, hint);
    }
    if editor.skill_master.is_some() {
        crate::editor::skill_master::refresh_ui(ui, editor, project);
        if path.as_str().starts_with("skills[")
            && let Some(grid) = editor.grids.get(&FieldPath::new("skills"))
        {
            refresh_grid(ui, &editor.target, project, grid, thumbs);
        }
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
    crate::editor::skill_master::refresh_ui(ui, editor, project);
    refresh_help(ui, editor, project);
}

/// Moves the selected outer row of every nested list under `outer_path`,
/// updating the shared row cell and the nested grid's current path key.
pub fn select_nested_row(editor: &mut RecordEditor, outer_path: &FieldPath, row: usize) {
    if outer_path.as_str() == "skills" && editor.skill_master.is_some() {
        crate::editor::skill_master::select_row(editor, row);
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
    crate::editor::skill_master::sync_from_grid(ui, editor);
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
        && let Some(timing) = effect_timing(effect_id)
        && let Some((width, height)) = source.size(bitmap)
        && let Some(frame) =
            gfx_ids::effect_frame_rect(width, height, u32::from(timing.frames.max(1)), 0)
    {
        crop = Some((frame.x, frame.y, frame.width, frame.height));
    }
    let native = crate::gfx_preview::bitmap_thumbnail(source, bitmap, crop, None)?;
    if gfx_file == gfx_ids::GFX_NPCS
        && !crate::gfx_preview::image_has_visible_pixels(&native)
        && let Some(base) = gfx_ids::npc_standing_frame(value)
    {
        // Ancient Wraith (graphic 171 in the 0.0.28 data) has all-black
        // stand/walk frames and visible art only in its attack frames (the
        // NPC sheet block is 18 resources at `base + 0..=17`; see
        // `crates/eostudio-render/src/actors/npc.rs` frame_resource_offset).
        // The inline thumbnail may show the first non-blank frame of the same
        // NPC; the live preview stays faithful to the chosen action.
        const NPC_SHEET_RESOURCES: u32 = 18;
        for offset in 1..NPC_SHEET_RESOURCES {
            let Some(id) = base.checked_add(offset) else {
                break;
            };
            let frame = BitmapRef::new(21, id);
            if let Some(image) = crate::gfx_preview::bitmap_thumbnail(source, frame, None, None)
                && crate::gfx_preview::image_has_visible_pixels(&image)
            {
                return Some(fit_image_height(image, GRAPHIC_THUMBNAIL_MAX_HEIGHT));
            }
        }
        return None;
    }
    Some(fit_image_height(native, GRAPHIC_THUMBNAIL_MAX_HEIGHT))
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
    let fallback = table_icon(&editor.target.table);
    for (path, gfx) in &editor.gfx_fields {
        if only.is_some_and(|wanted| wanted != path) {
            continue;
        }
        let value = match edit::value_at(project, &editor.target, path) {
            Ok(Value::Int(value)) => value,
            _ => 0,
        };
        let hint = format!(
            "{} graphic \u{2014} click to choose a graphic",
            project.gfx_display_name(&gfx.gfx_file)
        );
        if ui[gfx.button].hint_text() != hint {
            ui[gfx.button].set_hint(hint);
        }
        if !ui[gfx.button].caption().is_empty() {
            ui[gfx.button].set_caption("");
        }
        let image = editor
            .bitmaps
            .as_ref()
            .and_then(|source| graphic_field_thumbnail(source, &gfx.gfx_file, value))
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
        FieldBinding::Choice { widget, labels } => {
            let value = match edit::value_at(project, target, path) {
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
                    ComputedColumn::RequiredSpellCount => {
                        text = required_spell_count(row).to_string();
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
            } else if column.reference {
                let cell = grid_ref_cell(project, column.ref_table.as_deref(), Some(row), thumbs);
                text = cell.text;
                icon_key = cell.icon_key;
                image = cell.image;
                error = cell.error;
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
        Value::Int(number) => {
            if let Some(table) = table
                && let Ok(id) = u32::try_from(*number)
                && let Some(key) = project.lock.table(table).and_then(|lock| lock.key_of(id))
                && let Some(record) = project
                    .tables
                    .get(table)
                    .and_then(|records| records.get(key))
            {
                icon_key = record_icon(project, table, record).map(|mut icon| {
                    icon.size = eostudio::thumbs::ThumbSize::Small16;
                    icon
                });
                (record_display_name(project, table, key), false)
            } else {
                (format!("id {number}"), true)
            }
        }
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
                    format!("missing: {}", key.as_str())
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
    let Value::Struct(record) = row else {
        return String::new();
    };
    let mut parts = Vec::new();
    for name in [
        "str_requirement",
        "int_requirement",
        "wis_requirement",
        "agi_requirement",
        "con_requirement",
        "cha_requirement",
    ] {
        let value = match record.get(name) {
            Some(Value::Int(value)) if *value > 0 => *value,
            _ => continue,
        };
        let label = item_fields
            .iter()
            .find(|field| field.name == name)
            .map(field_label)
            .unwrap_or_else(|| humanize_name(name));
        let short = label.split_whitespace().next().unwrap_or(label.as_str());
        parts.push(format!("{short} {value}"));
    }
    if parts.is_empty() {
        "(none)".to_owned()
    } else {
        parts.join(", ")
    }
}

fn required_spell_count(row: &Value) -> usize {
    let Value::Struct(record) = row else {
        return 0;
    };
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
            compute_hint(&HintKind::DropRate, Some(&Value::Int(19_200))).map(|hint| hint.text),
            Some("30.00%".to_owned())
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
