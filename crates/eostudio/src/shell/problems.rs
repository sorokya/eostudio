//! The Problems panel and debounced live validation (M3 A6).
//!
//! Problems are stored keyed by record in the app model. After an edit the debounce timer
//! runs `validate_incremental` for the edited record and its affected referrers, and replaces
//! just those entries; very large full passes run on a bevel background task.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevel::{
    Align, Alignment, Bevel, Button, Canvas, Column, ComboBox, ComboStyle, Handle, Image,
    ImageList, Label, LinkLabel, ListItem, ListView, Menu, MenuItem, Panel, Point, TimerId,
    Tooltip, Ui,
};
use eostudio_core::edit::{FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::validate::{
    self, CHEST_OFF_MAP, COORD_OFF_MAP, LINKABLE_NUMBERS, Location, MISSING_GRAPHICS_LIBRARY,
    Problem, SIGN_OFF_MAP, SPAWN_OFF_MAP, Severity, TILE_OFF_MAP, WARP_OFF_MAP,
    WARP_TARGET_OFF_MAP,
};

use crate::app::App;
use crate::documents::DocKey;
use crate::editor::record as record_editor;
use crate::msg::{Msg, ProblemAction, ProblemsMsg};
use crate::shell::{dock, status};

/// Debounce before re-validating after an edit, undo/redo or save.
pub const VALIDATE_DEBOUNCE: Duration = Duration::from_millis(250);
/// Full validation takes longer than this and runs on a background task.
pub const SLOW_FULL_VALIDATION_MS: u64 = 50;

/// Handles to the Problems panel's widgets.
pub struct ProblemsWidgets {
    pub list: Handle<ListView<Msg>>,
    pub toolbar_row: Handle<Panel>,
    pub collapsed_row: Handle<Panel>,
    pub error_button: Handle<Button<Msg>>,
    pub warning_button: Handle<Button<Msg>>,
    pub info_button: Handle<Button<Msg>>,
    pub collapse_button: Handle<Button<Msg>>,
    pub rule_combo: Handle<ComboBox<Msg>>,
    pub places_button: Handle<Button<Msg>>,
    pub empty_label: Handle<Label>,
    pub clear_link: Handle<LinkLabel<Msg>>,
}

/// One displayed problem row (grouped duplicates share one row) with its formatted
/// location and plain-language message.
#[derive(Debug, Clone)]
pub struct ProblemRow {
    /// The first problem in the group, used for navigation to the record/map/tile.
    pub problem: Problem,
    /// Plain category name shown in the Category column (the raw code stays in the tooltip).
    pub category: String,
    /// Short display name plus position, shown in the Location column.
    pub location: String,
    /// Full raw location (table path, field path, coordinates), shown in the row tooltip.
    pub detail: String,
    /// Plain-language message shown in the Message column and copied by the menu.
    pub message: String,
    /// How many validation findings this row represents (always at least 1).
    pub count: usize,
    /// Display location of each grouped finding (maps show `(x,y)`), for the tooltip.
    pub places: Vec<String>,
    /// Every grouped finding in this row, in display order, for place navigation.
    pub members: Vec<Problem>,
}

impl ProblemRow {
    pub(crate) fn tooltip_text(&self) -> String {
        let mut text = format!("Location: {}", self.location);
        if self.detail != self.location && !self.detail.is_empty() {
            text.push_str(&format!("\nPath: {}", self.detail));
        }
        text.push_str(&format!("\nMessage: {}", self.message));
        text.push_str(&format!(
            "\nCategory: {}\nCode: {}",
            self.category, self.problem.code
        ));
        if self.count > 1 {
            text.push_str(&format!("\n{} places:", self.count));
            let mut shown = self.places.iter().take(24);
            for place in &mut shown {
                text.push_str(&format!("\n  {place}"));
            }
            if self.places.len() > 24 {
                text.push_str(&format!("\n  \u{2026} and {} more", self.places.len() - 24));
            }
        }
        text
    }
}

/// App-side state of the Problems panel.
pub struct ProblemsState {
    pub list: Handle<ListView<Msg>>,
    pub error_button: Handle<Button<Msg>>,
    pub warning_button: Handle<Button<Msg>>,
    pub info_button: Handle<Button<Msg>>,
    pub collapse_button: Handle<Button<Msg>>,
    pub rule_combo: Handle<ComboBox<Msg>>,
    pub places_button: Handle<Button<Msg>>,
    pub empty_label: Handle<Label>,
    pub clear_link: Handle<LinkLabel<Msg>>,
    pub toolbar_row: Handle<Panel>,
    pub collapsed_row: Handle<Panel>,
    /// Whether the Problems dock is collapsed to its title bar.
    pub collapsed: bool,
    /// Whether Output was open before Problems collapsed, so expanding restores it.
    collapsed_output_open: bool,
    /// Last laid-out body width in logical pixels, updated by the resize probe.
    pub panel_width: i32,
    /// Whether the columns use user-resized widths from the project settings
    /// rather than the panel-width-derived defaults.
    pub custom_widths: bool,
    /// Every current problem before severity filtering or column sorting.
    all: Vec<Problem>,
    /// Counter raised by every replacement or mutation of `all`, for the
    /// Start page's cheap change check.
    pub revision: u64,
    /// The filtered, sorted rows currently shown in the virtual list.
    pub view: Arc<Vec<ProblemRow>>,
    pub show_error: bool,
    pub show_warning: bool,
    pub show_info: bool,
    /// Selected rule/category filter (plain category name), or `None` for all.
    pub rule_filter: Option<String>,
    pub rule_categories: Vec<String>,
    pub sort_column: usize,
    pub sort_ascending: bool,
    pub timer: Option<TimerId>,
    pub pending_records: Vec<RecordRef>,
    pub pending_full: bool,
    /// Number of full validation tasks currently running on background threads.
    pub background_full: usize,
    pub generation: u64,
    pub last_full_ms: u64,
    pub last_incremental_us: u128,
    pub last_validate_us: u128,
}

impl ProblemsState {
    pub fn new(widgets: ProblemsWidgets) -> Self {
        Self {
            list: widgets.list,
            error_button: widgets.error_button,
            warning_button: widgets.warning_button,
            info_button: widgets.info_button,
            collapse_button: widgets.collapse_button,
            rule_combo: widgets.rule_combo,
            places_button: widgets.places_button,
            empty_label: widgets.empty_label,
            clear_link: widgets.clear_link,
            toolbar_row: widgets.toolbar_row,
            collapsed_row: widgets.collapsed_row,
            collapsed: false,
            collapsed_output_open: false,
            panel_width: 0,
            custom_widths: false,
            all: Vec::new(),
            revision: 0,
            view: Arc::new(Vec::new()),
            show_error: true,
            show_warning: true,
            show_info: true,
            rule_filter: None,
            rule_categories: Vec::new(),
            sort_column: 0,
            sort_ascending: true,
            timer: None,
            pending_records: Vec::new(),
            pending_full: false,
            background_full: 0,
            generation: 0,
            last_full_ms: 0,
            last_incremental_us: 0,
            last_validate_us: 0,
        }
    }

    /// Rebuilds the severity icons for a new light/dark face.
    pub(crate) fn refresh_theme(&self, ui: &mut Ui<Msg>) {
        ui[self.error_button].set_image(Some(severity_image(Severity::Error)));
        ui[self.warning_button].set_image(Some(severity_image(Severity::Warning)));
        ui[self.info_button].set_image(Some(severity_image(Severity::Info)));
        ui[self.list].set_small_images(severity_images());
    }

    /// Every current problem before filtering or sorting.
    pub fn all(&self) -> &[Problem] {
        &self.all
    }

    /// Replaces the whole problem set and raises the revision counter when it changed.
    pub fn set_all(&mut self, problems: Vec<Problem>) {
        if self.all != problems {
            self.all = problems;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    /// Mutates the problem set in place and raises the revision counter when it changed.
    pub fn edit_all(&mut self, edit: impl FnOnce(&mut Vec<Problem>)) {
        let before = self.all.clone();
        edit(&mut self.all);
        if self.all != before {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn severity_enabled(&self, severity: Severity) -> bool {
        match severity {
            Severity::Error => self.show_error,
            Severity::Warning => self.show_warning,
            Severity::Info => self.show_info,
        }
    }

    fn set_severity_enabled(&mut self, severity: Severity, enabled: bool) {
        match severity {
            Severity::Error => self.show_error = enabled,
            Severity::Warning => self.show_warning = enabled,
            Severity::Info => self.show_info = enabled,
        }
    }
}

/// The shared classic-colour 16×16 severity icon: red error disc, yellow
/// warning triangle or blue information disc.
pub fn severity_image(severity: Severity) -> Image {
    let icon = match severity {
        Severity::Error => eostudio::icons::Icon::Error,
        Severity::Warning => eostudio::icons::Icon::Warning,
        Severity::Info => eostudio::icons::Icon::Info,
    };
    eostudio::icons::image(icon)
}

fn severity_images() -> ImageList {
    let mut images = ImageList::new(16, 16);
    images.add(&severity_image(Severity::Error));
    images.add(&severity_image(Severity::Warning));
    images.add(&severity_image(Severity::Info));
    images
}

fn severity_index(severity: Severity) -> usize {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
        Severity::Info => "Info",
    }
}

fn severity_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

/// Plain info line for unresolved numbers that the Link Records command can
/// resolve. The app adds this synthetic problem; core validation does not.
pub(crate) fn linkable_numbers_problem(count: usize) -> Option<Problem> {
    if count == 0 {
        return None;
    }
    let message = if count == 1 {
        "1 number can be linked to its record".to_owned()
    } else {
        format!("{count} numbers can be linked to their records")
    };
    Some(Problem {
        severity: Severity::Info,
        code: LINKABLE_NUMBERS,
        location: Location::File {
            path: String::new(),
        },
        message,
    })
}

fn with_linkable_hint(mut problems: Vec<Problem>, count: usize) -> Vec<Problem> {
    problems.retain(|problem| problem.code != LINKABLE_NUMBERS);
    if let Some(hint) = linkable_numbers_problem(count) {
        problems.push(hint);
    }
    problems
}

/// Builds the Problems panel controls inside `body`: a top toggle-button row and the
/// virtual report list.
pub fn build_panel(ui: &mut Ui<Msg>, body: Handle<Panel>) -> ProblemsWidgets {
    let row = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 24),
    );
    let collapsed_row = ui.add(
        body,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 20),
    );
    ui.add(
        collapsed_row,
        LinkLabel::new("Show Problems")
            .bounds(8, 2, 120, 16)
            .on_click(Msg::Problems(ProblemsMsg::ToggleCollapsed)),
    );
    ui[collapsed_row].set_visible(false);
    let error_button = ui.add(
        row,
        Button::new("Errors (0)")
            .image(severity_image(Severity::Error))
            .toggle(true)
            .checked(true)
            .bounds(4, 1, 140, 21)
            .on_toggle(|on| Msg::Problems(ProblemsMsg::SetSeverity(Severity::Error, on))),
    );
    let warning_button = ui.add(
        row,
        Button::new("Warnings (0)")
            .image(severity_image(Severity::Warning))
            .toggle(true)
            .checked(true)
            .bounds(148, 1, 140, 21)
            .on_toggle(|on| Msg::Problems(ProblemsMsg::SetSeverity(Severity::Warning, on))),
    );
    let info_button = ui.add(
        row,
        Button::new("Info (0)")
            .image(severity_image(Severity::Info))
            .toggle(true)
            .checked(true)
            .bounds(292, 1, 120, 21)
            .on_toggle(|on| Msg::Problems(ProblemsMsg::SetSeverity(Severity::Info, on))),
    );
    let collapse_button = ui.add(
        row,
        Button::new("Collapse")
            .bounds(416, 1, 84, 21)
            .on_click(Msg::Problems(ProblemsMsg::ToggleCollapsed)),
    );
    let rule_combo = ui.add(
        row,
        ComboBox::new()
            .style(ComboStyle::DropDownList)
            .with_accessible_name("Filter by rule")
            .items(["All rules"])
            .with_selected(0)
            .bounds(508, 1, 158, 21)
            .on_change(|row| Msg::Problems(ProblemsMsg::SetRuleFilter(row))),
    );
    let places_button = ui.add(
        row,
        Button::new("Go to Place\u{2026}")
            .enabled(false)
            .with_hint("Choose one of a grouped problem's places")
            .bounds(672, 1, 122, 21)
            .on_click(Msg::Problems(ProblemsMsg::PlacesForSelected)),
    );
    // A transparent resize probe under the report list reports body width changes so the
    // Location and Message columns can share the remaining width.
    ui.add(
        body,
        Canvas::new()
            .align(Align::Client)
            .on_resize(|size| Msg::Problems(ProblemsMsg::PanelResized(size.width))),
    );
    let list = ui.add(
        body,
        ListView::new()
            .with_accessible_name("Problems")
            .with_style(bevel::ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .align(Align::Client)
            .small_images(severity_images())
            .column(Column::new("Severity").with_width(88))
            .column(Column::new("Category").with_width(132))
            .column(Column::new("Location").with_width(170))
            .column(Column::new("Message").with_width(360))
            .virtual_rows(0, |_| ListItem::new(""))
            .on_click(|row| Msg::Problems(ProblemsMsg::Preview(row)))
            .on_activate(|row| Msg::Problems(ProblemsMsg::Activate(row)))
            .on_change(|_| Msg::Problems(ProblemsMsg::SelectionChanged))
            .on_column_click(|column| Msg::Problems(ProblemsMsg::SortBy(column)))
            .on_context_menu(|row, point| Msg::Problems(ProblemsMsg::ContextMenu { row, point })),
    );
    let empty_label = ui.add(
        body,
        Label::new("No problems found")
            .alignment(Alignment::Center)
            .auto_size(false)
            .show_accel_char(false)
            .text_color(bevel::ColorRole::GrayText)
            .bounds(12, 52, 300, 18),
    );
    ui[empty_label].set_visible(false);
    let clear_link = ui.add(
        body,
        LinkLabel::new("Show All Problems")
            .bounds(12, 74, 140, 15)
            .on_click(Msg::Problems(ProblemsMsg::ClearFilters)),
    );
    ui[clear_link].set_visible(false);
    ProblemsWidgets {
        list,
        toolbar_row: row,
        collapsed_row,
        error_button,
        warning_button,
        info_button,
        collapse_button,
        rule_combo,
        places_button,
        empty_label,
        clear_link,
    }
}

/// Column widths for the Problems report: Severity, Code and Location stay
/// compact so Message gets the flexible remainder, even in the narrow dock
/// beside an open map. Location ellipsizes (the row tooltip carries the full
/// text).
fn problem_column_widths(usable: i32) -> [i32; 4] {
    let available = usable.max(260);
    let severity = if available < 620 { 72 } else { 96 };
    let code = if available < 620 {
        104
    } else if available < 900 {
        148
    } else {
        172
    };
    let location = if available < 620 {
        ((available * 18) / 100).clamp(84, 120)
    } else {
        ((available * 22) / 100).clamp(130, 220)
    };
    let message = (available - severity - code - location).max(80);
    [severity, code, location, message]
}

fn location_text(project: Option<&Project>, problem: &Problem) -> String {
    crate::display::problem_location(project, problem)
}

/// Stable identity of the record a problem belongs to: findings for the same code,
/// record and message are grouped into one expandable row.
fn problem_group_key(project: Option<&Project>, problem: &Problem) -> String {
    let identity = match &problem.location {
        Location::Record { table, key, .. } => format!("record:{table}:{key}"),
        Location::Attached {
            owner_table,
            owner_key,
            ..
        } => format!("record:{owner_table}:{owner_key}"),
        Location::Map { key, .. } => format!("map:{key}"),
        Location::File { path } => {
            let base = path
                .rsplit_once(':')
                .filter(|(_, line)| line.chars().all(|ch| ch.is_ascii_digit()))
                .map_or(path.as_str(), |(file, _)| file);
            format!("file:{base}")
        }
        Location::Gfx { file, entry_id } => format!("gfx:{file}:{entry_id}"),
        Location::GfxLibrary { file } => format!("gfxlib:{file}"),
        Location::Gui { screen, element } => {
            format!("gui:{screen}:{}", element.as_deref().unwrap_or(""))
        }
    };
    let message = crate::display::problem_message(project, problem);
    // Off-map findings on a map repeat the same sentence per coordinate; group
    // them per map and code so one map is one row with its places in the menu.
    let map_off_miss = matches!(&problem.location, Location::Map { .. })
        && matches!(
            problem.code,
            CHEST_OFF_MAP
                | SPAWN_OFF_MAP
                | SIGN_OFF_MAP
                | WARP_OFF_MAP
                | TILE_OFF_MAP
                | WARP_TARGET_OFF_MAP
                | COORD_OFF_MAP
        );
    if map_off_miss {
        format!("{}|{identity}", problem.code)
    } else {
        format!("{}|{identity}|{message}", problem.code)
    }
}

/// Splits a problem file location `path:line` into the path and optional line.
fn split_file_line(path: &str) -> (&str, Option<u32>) {
    match path.rsplit_once(':') {
        Some((file, line)) if line.chars().all(|ch| ch.is_ascii_digit()) => {
            (file, line.parse::<u32>().ok())
        }
        _ => (path, None),
    }
}

/// Display location of one grouped member (short coordinates for map lists).
fn place_text(project: Option<&Project>, problem: &Problem) -> String {
    match &problem.location {
        Location::Map {
            x: Some(x),
            y: Some(y),
            ..
        } => format!("({x},{y})"),
        _ => location_text(project, problem),
    }
}

/// Builds the grouped, formatted rows for `problems` (already filtered by severity).
fn build_problem_rows(project: Option<&Project>, problems: &[Problem]) -> Vec<ProblemRow> {
    let mut groups: Vec<(String, Vec<Problem>)> = Vec::new();
    let mut group_index: HashMap<String, usize> = HashMap::new();
    for problem in problems {
        let key = problem_group_key(project, problem);
        if let Some(&index) = group_index.get(&key) {
            groups[index].1.push(problem.clone());
        } else {
            group_index.insert(key.clone(), groups.len());
            groups.push((key, vec![problem.clone()]));
        }
    }
    groups
        .into_iter()
        .map(|(_, members)| {
            let first = members[0].clone();
            let count = members.len();
            let message = crate::display::problem_message(project, &first);
            let category = crate::display::problem_category(first.code);
            let places: Vec<String> = members.iter().map(|p| place_text(project, p)).collect();
            let location = if count == 1 {
                location_text(project, &first)
            } else if let Location::Map { key, .. } = &first.location {
                let name = crate::display::record_name_opt(project, "maps", key);
                format!("{name} ({count} places)")
            } else {
                format!("{} ({count} places)", location_text(project, &first))
            };
            let detail = if matches!(
                &first.location,
                Location::Gfx { .. } | Location::GfxLibrary { .. } | Location::Gui { .. }
            ) {
                String::new()
            } else if matches!(&first.location, Location::File { path } if path.starts_with("formulas.toml:"))
            {
                location_text(project, &first)
            } else {
                first.location.to_string()
            };
            ProblemRow {
                problem: first.clone(),
                category,
                location,
                detail: if first.code == LINKABLE_NUMBERS {
                    "Project".to_owned()
                } else {
                    detail
                },
                message,
                count,
                places,
                members,
            }
        })
        .collect()
}

/// Grouped problem rows in the Problems panel's default order, for the Start
/// page's short problem list.
pub(crate) fn grouped_problem_rows(
    project: Option<&Project>,
    problems: &[Problem],
) -> Vec<ProblemRow> {
    let mut rows = build_problem_rows(project, problems);
    sort_rows(&mut rows, 0, true);
    rows
}

pub(crate) fn counts(problems: &[Problem]) -> (usize, usize, usize) {
    let mut errors = 0;
    let mut warnings = 0;
    let mut infos = 0;
    for problem in problems {
        match problem.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
            Severity::Info => infos += 1,
        }
    }
    (errors, warnings, infos)
}

fn sort_rows(rows: &mut [ProblemRow], column: usize, ascending: bool) {
    rows.sort_by(|left, right| {
        let primary = match column {
            0 => severity_rank(left.problem.severity).cmp(&severity_rank(right.problem.severity)),
            1 => left.category.cmp(&right.category),
            2 => left.location.cmp(&right.location),
            _ => left.problem.message.cmp(&right.problem.message),
        };
        let tie = left
            .location
            .cmp(&right.location)
            .then_with(|| {
                severity_rank(left.problem.severity).cmp(&severity_rank(right.problem.severity))
            })
            .then_with(|| left.category.cmp(&right.category))
            .then_with(|| left.problem.message.cmp(&right.problem.message));
        let order = primary.then(tie);
        if ascending { order } else { order.reverse() }
    });
}

impl App {
    /// Initializes the Problems panel's empty state and sort indicator.
    pub(crate) fn refresh_problems_ui(&mut self, ui: &mut Ui<Msg>) {
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
    }

    /// Replaces the whole problem set after a full validation pass (for example on load).
    pub(crate) fn load_problems(
        &mut self,
        ui: &mut Ui<Msg>,
        problems: Vec<Problem>,
        validate_ms: u64,
        linkable_numbers: usize,
    ) {
        if let Some(timer) = self.problem_state.timer.take() {
            ui.kill_timer(timer);
        }
        self.problem_state.pending_records.clear();
        self.problem_state.pending_full = false;
        self.problem_state.generation = self.problem_state.generation.wrapping_add(1);
        self.problem_state.last_full_ms = validate_ms;
        let all = with_linkable_hint(problems, linkable_numbers);
        self.problem_state.set_all(all);
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all().to_vec();
        }
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
    }

    /// Starts a background full-plan summary of unresolved numbers for the
    /// info hint; results land through [`ProblemsMsg::LinkableReady`]. When
    /// `offer` is true the result may also show the Link Records question.
    pub(crate) fn refresh_linkable_numbers_background(&mut self, ui: &mut Ui<Msg>, offer: bool) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let token = self.problem_state.generation;
        let project_token = self.open_generation;
        let project = Arc::clone(&open.project);
        ui.spawn(async move {
            let summary = eostudio_core::link::linkable_summary(&project);
            Msg::Problems(ProblemsMsg::LinkableReady {
                token,
                project_token,
                summary,
                offer,
            })
        });
    }

    /// Replaces the synthetic linkable-numbers info row with the latest count.
    pub(crate) fn set_linkable_numbers(&mut self, ui: &mut Ui<Msg>, count: usize) {
        self.problem_state.edit_all(|all| {
            all.retain(|problem| problem.code != LINKABLE_NUMBERS);
            if let Some(hint) = linkable_numbers_problem(count) {
                all.push(hint);
            }
        });
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all().to_vec();
        }
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
    }

    pub(crate) fn clear_problems(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.problem_state.timer.take() {
            ui.kill_timer(timer);
        }
        self.problem_state.pending_records.clear();
        self.problem_state.pending_full = false;
        self.problem_state.generation = self.problem_state.generation.wrapping_add(1);
        self.problem_state.set_all(Vec::new());
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
    }

    /// Schedules a debounced validation pass. A record edit is incremental; `full` requests a
    /// complete pass (used after save and from Project > Validate).
    pub(crate) fn schedule_validation(
        &mut self,
        ui: &mut Ui<Msg>,
        changed: Option<RecordRef>,
        full: bool,
    ) {
        if self.open.is_none() {
            return;
        }
        if full {
            self.problem_state.pending_full = true;
            self.problem_state.pending_records.clear();
        } else if let Some(changed) = changed {
            if self.problem_state.pending_full {
                self.problem_state.pending_records.clear();
            } else if !self.problem_state.pending_records.contains(&changed) {
                self.problem_state.pending_records.push(changed);
            }
        } else {
            self.problem_state.pending_full = true;
        }
        self.problem_state.generation = self.problem_state.generation.wrapping_add(1);
        if let Some(timer) = self.problem_state.timer.take() {
            ui.kill_timer(timer);
        }
        self.problem_state.timer =
            Some(ui.set_timer(VALIDATE_DEBOUNCE, Msg::Problems(ProblemsMsg::Validate)));
    }

    pub(crate) fn handle_problems(&mut self, ui: &mut Ui<Msg>, message: ProblemsMsg) {
        if matches!(
            message,
            ProblemsMsg::Preview(_) | ProblemsMsg::Activate(_) | ProblemsMsg::ContextMenu { .. }
        ) {
            self.reopen_problems_for_map(ui);
        }
        match message {
            ProblemsMsg::Validate => self.run_pending_validation(ui),
            ProblemsMsg::FullReady {
                token,
                problems,
                linkable_numbers,
                validate_ms,
                announce,
            } => {
                self.problem_state.background_full =
                    self.problem_state.background_full.saturating_sub(1);
                if self.open.is_none() {
                    return;
                }
                if token != self.problem_state.generation {
                    // Another edit landed while validation ran: run a fresh
                    // full pass on the current project so Problems never stays
                    // on "Validating project…" or shows stale findings.
                    if let Some(timer) = self.problem_state.timer.take() {
                        ui.kill_timer(timer);
                    }
                    self.problem_state.pending_records.clear();
                    self.problem_state.pending_full = false;
                    self.start_full_validation(ui, announce);
                    return;
                }
                self.problem_state.last_full_ms = validate_ms;
                let all = with_linkable_hint(problems, linkable_numbers);
                self.problem_state.set_all(all);
                if let Some(open) = self.open.as_mut() {
                    open.problems = self.problem_state.all().to_vec();
                }
                self.refresh_problems_view(ui);
                self.sync_problem_status(ui);
                if announce {
                    let message = format!(
                        "Validated project: {} problem(s)",
                        self.problem_state.all().len()
                    );
                    status::set_message(ui, self.status, message.clone());
                    self.log_output(ui, message);
                }
            }
            ProblemsMsg::LinkableReady {
                token,
                project_token,
                summary,
                offer,
            } => {
                if token != self.problem_state.generation
                    || project_token != self.open_generation
                    || self.open.is_none()
                {
                    return;
                }
                let total = summary.total;
                self.set_linkable_numbers(ui, total);
                if offer {
                    self.offer_link_prompt(ui, summary, project_token);
                }
            }
            ProblemsMsg::SetSeverity(severity, enabled) => {
                self.problem_state.set_severity_enabled(severity, enabled);
                self.refresh_problems_view(ui);
            }
            ProblemsMsg::SetRuleFilter(index) => {
                self.problem_state.rule_filter = match index {
                    None | Some(0) => None,
                    Some(index) => self.problem_state.rule_categories.get(index - 1).cloned(),
                };
                self.refresh_problems_view(ui);
            }
            ProblemsMsg::ClearFilters => {
                self.problem_state.show_error = true;
                self.problem_state.show_warning = true;
                self.problem_state.show_info = true;
                self.problem_state.rule_filter = None;
                self.refresh_problems_view(ui);
            }
            ProblemsMsg::SelectionChanged => {
                if let Some(row) = ui[self.problem_state.list].selected() {
                    self.show_problem_status(ui, row);
                }
                self.refresh_problem_buttons(ui);
            }
            ProblemsMsg::PlacesForSelected => {
                if let Some(row) = ui[self.problem_state.list].selected() {
                    self.problems_places_menu(ui, row);
                }
            }
            ProblemsMsg::PlacesMenu { row } => self.problems_places_menu(ui, row),
            ProblemsMsg::SortBy(column) => {
                if column == self.problem_state.sort_column {
                    self.problem_state.sort_ascending = !self.problem_state.sort_ascending;
                } else {
                    self.problem_state.sort_column = column;
                    self.problem_state.sort_ascending = true;
                }
                self.refresh_problems_view(ui);
            }
            ProblemsMsg::Activate(row) => self.activate_problem_row(ui, row),
            ProblemsMsg::Preview(row) => {
                self.activate_problem_row_mode(ui, row, true);
                self.show_problem_status(ui, row);
                // Previewing from a single click keeps keyboard focus in the Problems list.
                ui.focus(self.problem_state.list);
            }
            ProblemsMsg::ContextMenu { row, point } => {
                self.problems_context_menu(ui, row, point);
            }
            ProblemsMsg::ContextAction { row, action } => {
                let Some(entry) = self.problem_state.view.get(row).cloned() else {
                    return;
                };
                match action {
                    ProblemAction::GoTo => self.activate_problem(ui, &entry.problem),
                    ProblemAction::GoToPlace(place) => {
                        if let Some(problem) = entry.members.get(place) {
                            self.activate_problem(ui, problem);
                        }
                    }
                    ProblemAction::CopyMessage => {
                        ui.set_clipboard_text(entry.message.clone());
                        status::set_message(ui, self.status, "Copied problem message");
                    }
                    ProblemAction::LinkNumbers => self.link_numbers_to_records(ui),
                    ProblemAction::ImportGraphics => self.open_import_dialog(ui),
                    ProblemAction::OpenFile | ProblemAction::OpenFolder => {
                        if let Location::File { path } = &entry.problem.location {
                            let (file, _line) = split_file_line(path);
                            let root = self
                                .open
                                .as_ref()
                                .map(|open| open.path.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let full = if root.is_empty() {
                                file.to_owned()
                            } else {
                                format!("{root}/{file}")
                            };
                            if action == ProblemAction::OpenFile
                                && crate::external_open::can_open_file(file)
                            {
                                self.open_external_path(ui, &full, true);
                            } else {
                                let folder = std::path::Path::new(&full)
                                    .parent()
                                    .map(|parent| parent.to_string_lossy().into_owned())
                                    .unwrap_or(full);
                                self.open_external_path(ui, &folder, false);
                            }
                        }
                    }
                }
            }
            ProblemsMsg::PanelResized(width) => {
                self.problem_state.panel_width = width;
                if !self.problem_state.custom_widths {
                    let list = self.problem_state.list;
                    let usable = crate::list_style::report_usable_width(
                        ui,
                        list,
                        width,
                        self.problem_state.view.len(),
                    );
                    for (index, width) in problem_column_widths(usable).into_iter().enumerate() {
                        ui[list].set_column_width(index, width);
                    }
                }
                self.update_problem_empty_state(ui);
            }
            ProblemsMsg::ToggleCollapsed => self.toggle_problems_collapsed(ui),
        }
    }

    /// F8 / Shift+F8: go to the next or previous validation problem.
    pub(crate) fn problem_next(&mut self, ui: &mut Ui<Msg>, forward: bool) {
        let count = self.problem_state.view.len();
        if count == 0 {
            status::set_message(ui, self.status, "No problems");
            return;
        }
        let list = self.problem_state.list;
        let current = ui[list].selected();
        let target = match (current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(current), true) => (current + 1) % count,
            (Some(current), false) => (current + count - 1) % count,
        };
        ui[list].set_selected(Some(target));
        self.refresh_problem_buttons(ui);
        self.activate_problem_row_mode(ui, target, false);
    }

    fn run_pending_validation(&mut self, ui: &mut Ui<Msg>) {
        if let Some(timer) = self.problem_state.timer.take() {
            ui.kill_timer(timer);
        }
        if self.open.is_none() {
            self.problem_state.pending_records.clear();
            self.problem_state.pending_full = false;
            return;
        }
        if self.problem_state.pending_full {
            self.problem_state.pending_full = false;
            self.start_full_validation(ui, false);
        } else if !self.problem_state.pending_records.is_empty() {
            let changed = std::mem::take(&mut self.problem_state.pending_records);
            self.run_incremental_validation(ui, &changed);
        }
    }

    fn run_incremental_validation(&mut self, ui: &mut Ui<Msg>, changed: &[RecordRef]) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let start = Instant::now();
        let update = validate::validate_incremental(&open.project, &open.refs, changed);
        let elapsed = start.elapsed();
        self.problem_state.last_incremental_us = elapsed.as_micros();
        self.problem_state.last_validate_us = elapsed.as_micros();
        self.problem_state
            .edit_all(|all| validate::apply_incremental(all, &update));
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all().to_vec();
        }
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
    }

    /// Runs a full validation immediately, or on a background task if the last full pass was
    /// slower than 50 ms.
    pub(crate) fn validate_project_full(&mut self, ui: &mut Ui<Msg>, announce: bool) {
        if self.open.is_none() {
            return;
        }
        if announce {
            status::set_message(ui, self.status, "Validating project\u{2026}");
        }
        self.start_full_validation(ui, announce);
    }

    fn start_full_validation(&mut self, ui: &mut Ui<Msg>, announce: bool) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let token = self.problem_state.generation;
        let project_arc = Arc::clone(&open.project);
        let refs_arc = Arc::clone(&open.refs);
        let source = self.bitmaps.clone();
        if self.problem_state.last_full_ms > SLOW_FULL_VALIDATION_MS {
            let project = open.project.clone();
            let refs = open.refs.clone();
            self.problem_state.background_full += 1;
            ui.spawn(async move {
                let start = Instant::now();
                let problems = crate::app::validate_with_source(&project, &refs, source.as_ref());
                let elapsed = start.elapsed().as_millis();
                let validate_ms = elapsed.min(u128::from(u64::MAX)) as u64;
                let linkable_numbers = eostudio_core::link::linkable_count(&project);
                Msg::Problems(ProblemsMsg::FullReady {
                    token,
                    problems,
                    linkable_numbers,
                    validate_ms,
                    announce,
                })
            });
            return;
        }
        let start = Instant::now();
        let problems = crate::app::validate_with_source(&project_arc, &refs_arc, source.as_ref());
        let elapsed = start.elapsed();
        let validate_ms = elapsed.as_millis().min(u128::from(u64::MAX)) as u64;
        self.problem_state.last_full_ms = validate_ms;
        self.problem_state.last_validate_us = elapsed.as_micros();
        let existing_hint = self
            .problem_state
            .all()
            .iter()
            .find(|problem| problem.code == LINKABLE_NUMBERS)
            .cloned();
        let mut problems = problems;
        if let Some(hint) = existing_hint {
            problems.push(hint);
        }
        self.problem_state.set_all(problems);
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all().to_vec();
        }
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
        // The full linking plan is a background task even when validation is
        // fast, so typing or opening never runs it on the UI thread.
        let project_token = self.open_generation;
        ui.spawn(async move {
            let summary = eostudio_core::link::linkable_summary(&project_arc);
            Msg::Problems(ProblemsMsg::LinkableReady {
                token,
                project_token,
                summary,
                offer: false,
            })
        });
        if announce {
            let message = format!(
                "Validated project: {} problem(s)",
                self.problem_state.all().len()
            );
            status::set_message(ui, self.status, message.clone());
            self.log_output(ui, message);
        }
    }

    fn refresh_rule_combo(&mut self, ui: &mut Ui<Msg>) {
        let mut categories: Vec<String> = self
            .problem_state
            .all()
            .iter()
            .map(|problem| crate::display::problem_category(problem.code))
            .collect();
        categories.sort();
        categories.dedup();
        if let Some(filter) = self.problem_state.rule_filter.clone()
            && !categories.contains(&filter)
        {
            self.problem_state.rule_filter = None;
        }
        let combo = self.problem_state.rule_combo;
        if categories != self.problem_state.rule_categories {
            let mut items = vec!["All rules".to_owned()];
            items.extend(categories.iter().cloned());
            ui[combo].set_items(items);
            self.problem_state.rule_categories = categories;
        }
        let selected = self
            .problem_state
            .rule_filter
            .as_ref()
            .and_then(|filter| {
                self.problem_state
                    .rule_categories
                    .iter()
                    .position(|category| category == filter)
            })
            .map_or(0, |index| index + 1);
        ui[combo].set_selected(Some(selected));
    }

    pub(crate) fn refresh_problems_view(&mut self, ui: &mut Ui<Msg>) {
        self.refresh_rule_combo(ui);
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let filtered: Vec<Problem> = self
            .problem_state
            .all()
            .iter()
            .filter(|problem| self.problem_state.severity_enabled(problem.severity))
            .filter(|problem| {
                self.problem_state
                    .rule_filter
                    .as_ref()
                    .is_none_or(|filter| crate::display::problem_category(problem.code) == *filter)
            })
            .cloned()
            .collect();
        let mut rows = build_problem_rows(project, &filtered);
        sort_rows(
            &mut rows,
            self.problem_state.sort_column,
            self.problem_state.sort_ascending,
        );
        let view = Arc::new(rows);
        let list = self.problem_state.list;
        let width = if self.problem_state.panel_width > 0 {
            self.problem_state.panel_width
        } else {
            ui.widget_rect(list).map_or(600, |rect| rect.width)
        };
        if !self.problem_state.custom_widths {
            let usable = crate::list_style::report_usable_width(ui, list, width, view.len());
            for (index, width) in problem_column_widths(usable).into_iter().enumerate() {
                ui[list].set_column_width(index, width);
            }
        }
        let closure_view = view.clone();
        ui[list].set_virtual_rows(view.len(), move |row| {
            let Some(entry) = closure_view.get(row) else {
                return ListItem::new("");
            };
            ListItem::new(severity_label(entry.problem.severity))
                .image(severity_index(entry.problem.severity))
                .subitem(entry.category.clone())
                .subitem(entry.location.clone())
                .subitem(entry.message.clone())
                .tooltip(Tooltip::new(entry.tooltip_text()))
        });
        ui[list].set_sort_indicator(Some((
            self.problem_state.sort_column,
            self.problem_state.sort_ascending,
        )));
        self.problem_state.view = view;
        self.refresh_problem_buttons(ui);
    }

    /// Shows the selected problem row's whole text in the status bar so a
    /// message cut off by a narrow dock keeps its full wording one click away.
    fn show_problem_status(&self, ui: &mut Ui<Msg>, row: usize) {
        let Some(entry) = self.problem_state.view.get(row) else {
            return;
        };
        let text = if entry.location.trim().is_empty() {
            entry.message.clone()
        } else {
            format!("{} \u{2014} {}", entry.location, entry.message)
        };
        status::set_message(ui, self.status, text);
    }

    fn refresh_problem_buttons(&mut self, ui: &mut Ui<Msg>) {
        let (errors, warnings, infos) = counts(self.problem_state.all());
        let error_button = self.problem_state.error_button;
        ui[error_button].set_caption(format!("Errors ({errors})"));
        ui[error_button].set_checked(self.problem_state.show_error);
        let warning_button = self.problem_state.warning_button;
        ui[warning_button].set_caption(format!("Warnings ({warnings})"));
        ui[warning_button].set_checked(self.problem_state.show_warning);
        let info_button = self.problem_state.info_button;
        ui[info_button].set_caption(format!("Info ({infos})"));
        ui[info_button].set_checked(self.problem_state.show_info);
        let collapse_button = self.problem_state.collapse_button;
        ui[collapse_button].set_caption(if self.problem_state.collapsed {
            "Expand"
        } else {
            "Collapse"
        });
        let list = self.problem_state.list;
        let places = self.problem_state.places_button;
        let grouped_selected = ui[list]
            .selected()
            .and_then(|row| self.problem_state.view.get(row))
            .is_some_and(|row| row.count > 1);
        ui[places].set_enabled(grouped_selected && !self.problem_state.collapsed);
        self.update_problem_empty_state(ui);
    }

    fn update_problem_empty_state(&mut self, ui: &mut Ui<Msg>) {
        let list = self.problem_state.list;
        let label = self.problem_state.empty_label;
        let link = self.problem_state.clear_link;
        let width = if self.problem_state.panel_width > 0 {
            self.problem_state.panel_width
        } else {
            ui.widget_rect(list).map_or(600, |rect| rect.width)
        };
        let empty = self.problem_state.view.is_empty() && !self.problem_state.collapsed;
        let all_empty = self.problem_state.all().is_empty();
        let all_hidden = !self.problem_state.show_error
            && !self.problem_state.show_warning
            && !self.problem_state.show_info;
        let caption = if all_empty {
            "No problems found"
        } else if all_hidden {
            "All severities hidden"
        } else if self.problem_state.rule_filter.is_some() {
            "No problems match the filter"
        } else {
            "No problems found"
        };
        ui[label].set_caption(caption);
        ui[label].set_bounds(12, 52, (width - 24).max(120), 18);
        ui[label].set_visible(empty);
        let show_clear = empty && !all_empty;
        if show_clear {
            let x = ((width - 130) / 2).max(12);
            ui[link].set_bounds(x, 74, 130, 15);
        }
        ui[link].set_visible(show_clear);
    }

    fn toggle_problems_collapsed(&mut self, ui: &mut Ui<Msg>) {
        let collapse = !self.problem_state.collapsed;
        let toolbar = self.problem_state.toolbar_row;
        let collapsed_row = self.problem_state.collapsed_row;
        let list = self.problem_state.list;
        if collapse {
            let output_open = !ui[self.dock]
                .is_panel_closed(dock::OUTPUT_ID)
                .unwrap_or(true);
            self.problem_state.collapsed_output_open = output_open;
            if output_open {
                ui.close_panel(self.output_panel);
            }
            dock::set_bottom_height(ui, self.dock, 40);
            ui[toolbar].set_visible(false);
            ui[list].set_visible(false);
            ui[collapsed_row].set_visible(true);
            self.problem_state.collapsed = true;
        } else {
            let height = self
                .settings
                .problems_dock_height
                .unwrap_or_else(|| dock::default_bottom_height(ui, self.dock));
            dock::set_bottom_height(ui, self.dock, height);
            if self.problem_state.collapsed_output_open {
                ui.show_panel(self.output_panel);
                self.problem_state.collapsed_output_open = false;
            }
            ui[toolbar].set_visible(true);
            ui[list].set_visible(true);
            ui[collapsed_row].set_visible(false);
            self.problem_state.collapsed = false;
            ui.activate_panel(self.problems_panel);
        }
        self.refresh_view_checks(ui);
        self.refresh_problem_buttons(ui);
    }

    pub(crate) fn sync_problem_status(&mut self, ui: &mut Ui<Msg>) {
        status::set_problems(ui, self.status, self.problem_state.all());
        crate::shell::badges::update_problems(self, ui);
    }

    fn problems_context_menu(&mut self, ui: &mut Ui<Msg>, row: usize, point: Point) {
        if row >= self.problem_state.view.len() {
            return;
        }
        let list = self.problem_state.list;
        let Some(rect) = ui.widget_rect(list) else {
            return;
        };
        let Some(origin) = ui.form_client_origin(self.form) else {
            return;
        };
        let client = Point::new(rect.x - origin.x + point.x, rect.y - origin.y + point.y);
        ui[list].set_selected(Some(row));
        let entry = self.problem_state.view[row].clone();
        if entry.problem.code == LINKABLE_NUMBERS {
            let menu = Menu::new()
                .item(MenuItem::new("&Link Now").on_click(Msg::Problems(
                    ProblemsMsg::ContextAction {
                        row,
                        action: ProblemAction::LinkNumbers,
                    },
                )))
                .item(MenuItem::new("&Copy message").on_click(Msg::Problems(
                    ProblemsMsg::ContextAction {
                        row,
                        action: ProblemAction::CopyMessage,
                    },
                )));
            ui.popup_menu(self.form, menu, client);
            return;
        }
        let mut menu = Menu::new();
        if entry.problem.code == MISSING_GRAPHICS_LIBRARY {
            menu = menu.item(
                MenuItem::new("&Import Graphics\u{2026}").on_click(Msg::Problems(
                    ProblemsMsg::ContextAction {
                        row,
                        action: ProblemAction::ImportGraphics,
                    },
                )),
            );
        }
        menu = menu.item(MenuItem::new("&Go to").on_click(Msg::Problems(
            ProblemsMsg::ContextAction {
                row,
                action: ProblemAction::GoTo,
            },
        )));
        if entry.count > 1 {
            let mut places = Menu::new();
            for (index, place) in entry.places.iter().enumerate() {
                places = places.item(MenuItem::new(format!("{}. {place}", index + 1)).on_click(
                    Msg::Problems(ProblemsMsg::ContextAction {
                        row,
                        action: ProblemAction::GoToPlace(index),
                    }),
                ));
            }
            menu = menu.submenu(format!("Go to &Place ({})", entry.count), places);
        }
        if let Location::File { path } = &entry.problem.location {
            let (file, _) = split_file_line(path);
            if crate::external_open::can_open_file(file) {
                menu = menu.item(MenuItem::new("Open &File").on_click(Msg::Problems(
                    ProblemsMsg::ContextAction {
                        row,
                        action: ProblemAction::OpenFile,
                    },
                )));
            }
            menu = menu.item(MenuItem::new("Open F&older").on_click(Msg::Problems(
                ProblemsMsg::ContextAction {
                    row,
                    action: ProblemAction::OpenFolder,
                },
            )));
        }
        menu = menu.item(MenuItem::new("&Copy message").on_click(Msg::Problems(
            ProblemsMsg::ContextAction {
                row,
                action: ProblemAction::CopyMessage,
            },
        )));
        ui.popup_menu(self.form, menu, client);
    }

    fn problems_places_menu(&mut self, ui: &mut Ui<Msg>, row: usize) {
        let Some(entry) = self.problem_state.view.get(row).cloned() else {
            return;
        };
        if entry.count <= 1 {
            self.activate_problem(ui, &entry.problem);
            return;
        }
        let button = self.problem_state.places_button;
        let Some(rect) = ui.widget_rect(button) else {
            return;
        };
        let Some(origin) = ui.form_client_origin(self.form) else {
            return;
        };
        let client = Point::new(rect.x - origin.x, rect.bottom() - origin.y);
        let mut menu = Menu::new();
        for (index, place) in entry.places.iter().enumerate() {
            menu = menu.item(MenuItem::new(format!("{}. {place}", index + 1)).on_click(
                Msg::Problems(ProblemsMsg::ContextAction {
                    row,
                    action: ProblemAction::GoToPlace(index),
                }),
            ));
        }
        ui.popup_menu(self.form, menu, client);
    }

    fn activate_problem_row(&mut self, ui: &mut Ui<Msg>, row: usize) {
        self.activate_problem_row_mode(ui, row, false);
    }

    fn activate_problem_row_mode(&mut self, ui: &mut Ui<Msg>, row: usize, preview: bool) {
        let Some(entry) = self.problem_state.view.get(row).cloned() else {
            return;
        };
        self.activate_problem_mode(ui, &entry.problem, preview);
    }

    pub(crate) fn activate_problem(&mut self, ui: &mut Ui<Msg>, problem: &Problem) {
        self.activate_problem_mode(ui, problem, false);
    }

    fn activate_problem_mode(&mut self, ui: &mut Ui<Msg>, problem: &Problem, preview: bool) {
        if problem.code == LINKABLE_NUMBERS {
            if !preview {
                self.link_numbers_to_records(ui);
            }
            return;
        }
        match &problem.location {
            Location::Map { key, x, y, .. } => {
                let tile = match (x, y) {
                    (Some(x), Some(y)) => Some((*x, *y)),
                    _ => None,
                };
                let key = key.clone();
                self.reveal_map_at(ui, &key, tile, preview);
            }
            Location::Gfx { file, entry_id } => {
                let _ = preview;
                self.open_gfx_sheet(ui, file, *entry_id);
            }
            Location::GfxLibrary { .. } => {
                if !preview {
                    self.open_import_dialog(ui);
                }
            }
            Location::File { path } => {
                let (file_part, line) = split_file_line(path);
                if let Some(field_text) = file_part.strip_prefix("formulas.toml:") {
                    let field = eostudio_core::formulas::FormulaField::parse(field_text);
                    self.open_document(DocKey::Formulas, ui);
                    if let Some(field) = field {
                        let row = self
                            .documents
                            .iter()
                            .find(|document| document.key == DocKey::Formulas)
                            .and_then(|document| document.formula.as_ref())
                            .and_then(|formula| {
                                formula.items.iter().position(|(item, _)| *item == field)
                            });
                        if let Some(row) = row {
                            self.handle_formula_message(
                                ui,
                                crate::msg::FormulaMsg::Select {
                                    doc: DocKey::Formulas,
                                    row,
                                },
                            );
                        }
                    }
                    if let Some(index) = self
                        .documents
                        .iter()
                        .position(|document| document.key == DocKey::Formulas)
                        && let Some(formula) = self.documents[index].formula.as_ref()
                    {
                        ui.focus(formula.expression_edit);
                    }
                    return;
                }
                let line = line.unwrap_or(1);
                let broken = self
                    .open
                    .as_ref()
                    .and_then(|open| open.project.broken_file(file_part).cloned());
                if let Some(broken) = broken {
                    if broken.merge_conflict {
                        ui.show_panel(self.git_panel);
                        ui.activate_panel(self.git_panel);
                        let name = crate::display::changed_path_title(
                            self.open.as_ref().map(|open| open.project.as_ref()),
                            file_part,
                        );
                        status::set_message(
                            ui,
                            self.status,
                            format!("{name} has a merge conflict; resolve it in the Git panel"),
                        );
                    } else {
                        let name = crate::display::changed_path_title(
                            self.open.as_ref().map(|open| open.project.as_ref()),
                            file_part,
                        );
                        status::set_message(
                            ui,
                            self.status,
                            format!(
                                "{name} can't be read; fix the file on disk and it will reload"
                            ),
                        );
                    }
                    return;
                }
                if let Some(relative) = file_part.strip_prefix("client/")
                    && self
                        .open
                        .as_ref()
                        .is_some_and(|open| open.project.client_files.contains_key(relative))
                {
                    let relative = relative.to_owned();
                    self.open_text_at_mode(ui, &relative, line, preview);
                } else if let Some(relative) = file_part.strip_prefix("quests/")
                    && let Some((stem, _extension)) = relative.rsplit_once('.')
                    && let Ok(key) = Key::new(stem)
                {
                    if preview {
                        self.open_quest_at_preview(ui, &key, Some(line), None);
                    } else {
                        self.open_quest_at(ui, &key, Some(line), None);
                    }
                } else {
                    let name = crate::display::changed_path_title(
                        self.open.as_ref().map(|open| open.project.as_ref()),
                        file_part,
                    );
                    status::set_message(ui, self.status, name);
                }
            }
            Location::Record { table, key, path } => {
                if table == "maps" {
                    let key = key.clone();
                    if preview {
                        self.open_map_at_preview(ui, &key, None);
                    } else {
                        self.open_map_at(ui, &key, None);
                    }
                    return;
                }
                let doc = DocKey::Record {
                    table: table.clone(),
                    key: key.clone(),
                };
                if preview {
                    self.open_document_preview(doc.clone(), ui);
                } else {
                    self.open_document(doc.clone(), ui);
                }
                self.focus_problem_field(ui, &doc, path);
            }
            Location::Attached {
                owner_table,
                owner_key,
                table,
                index,
                path,
            } => {
                let doc = DocKey::Record {
                    table: owner_table.clone(),
                    key: owner_key.clone(),
                };
                if preview {
                    self.open_document_preview(doc.clone(), ui);
                } else {
                    self.open_document(doc.clone(), ui);
                }
                let full = if path.as_str().is_empty() {
                    format!("{table}[{index}]")
                } else {
                    format!("{table}[{index}].{}", path.as_str())
                };
                self.focus_problem_field(ui, &doc, &FieldPath::new(full));
            }
            Location::Gui { screen, element } => {
                let key = if screen.is_empty() {
                    DocKey::GuiTheme
                } else {
                    DocKey::GuiScreen(screen.clone())
                };
                self.open_document(key.clone(), ui);
                if let Some(part) = element.clone() {
                    crate::gui_doc::select_part(self, ui, &key, Some(part));
                } else if let Some(document) =
                    self.documents.iter().find(|document| document.key == key)
                {
                    if let Some(gui) = document.gui.as_ref() {
                        ui.focus(gui.surface);
                    } else if let Some(theme) = document.gui_theme.as_ref() {
                        ui.focus(theme.colors_list);
                    }
                }
            }
        }
    }

    fn focus_problem_field(&mut self, ui: &mut Ui<Msg>, doc: &DocKey, path: &FieldPath) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(editor) = self
            .documents
            .iter_mut()
            .find(|document| &document.key == doc)
            .and_then(|document| document.editor.as_mut())
        else {
            return;
        };
        if record_editor::focus_field(ui, editor, &open.project, path)
            && let DocKey::Record { table, .. } = doc
        {
            self.remembered_tabs
                .insert(table.clone(), editor.active_tab_caption());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_map_dock_gives_message_the_flexible_width() {
        for available in [516, 596, 736, 1076, 1636] {
            let widths = problem_column_widths(available);
            assert_eq!(
                widths.iter().sum::<i32>(),
                available,
                "usable {available}: {widths:?}"
            );
            assert!(
                widths[3] >= widths[2] * 2,
                "usable {available}: Message {widths:?} gets the flexible width while Location ellipsizes"
            );
            let location_cap = if available < 620 { 120 } else { 220 };
            assert!(
                widths[2] <= location_cap,
                "usable {available}: Location stays compact: {widths:?}"
            );
        }
    }

    #[test]
    fn severity_icons_are_distinct_opaque_16x16_originals() {
        let mut seen = Vec::new();
        for severity in [Severity::Error, Severity::Warning, Severity::Info] {
            let image = severity_image(severity);
            assert_eq!((image.width(), image.height()), (16, 16));
            assert!(image.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 0));
            assert!(!seen.contains(&image.rgba().to_vec()));
            seen.push(image.rgba().to_vec());
        }
    }
}
