//! The Problems panel and debounced live validation (M3 A6).
//!
//! Problems are stored keyed by record in the app model. After an edit the debounce timer
//! runs `validate_incremental` for the edited record and its affected referrers, and replaces
//! just those entries; very large full passes run on a bevel background task.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bevel::{
    Align, Bevel, Button, Canvas, Column, Handle, Image, ImageList, LinkLabel, ListItem, ListView,
    Menu, MenuItem, Panel, Point, TimerId, Tooltip, Ui,
};
use eostudio_core::edit::{FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::schema::Role;
use eostudio_core::validate::{self, Location, Problem, Severity};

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
}

/// One displayed problem row (grouped duplicates share one row) with its formatted
/// location and plain-language message.
#[derive(Debug, Clone)]
pub struct ProblemRow {
    /// The first problem in the group, used for navigation to the record/map/tile.
    pub problem: Problem,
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
    fn tooltip_text(&self) -> String {
        let mut text = format!("Location: {}", self.location);
        if self.detail != self.location && !self.detail.is_empty() {
            text.push_str(&format!("\nPath: {}", self.detail));
        }
        text.push_str(&format!("\nMessage: {}", self.message));
        if self.count > 1 {
            text.push_str(&format!("\n{} places:", self.count));
            let mut shown = self.places.iter().take(24);
            for place in &mut shown {
                text.push_str(&format!("\n  {place}"));
            }
            if self.places.len() > 24 {
                text.push_str(&format!("\n  ... and {} more", self.places.len() - 24));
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
    pub all: Vec<Problem>,
    /// The filtered, sorted rows currently shown in the virtual list.
    pub view: Arc<Vec<ProblemRow>>,
    pub show_error: bool,
    pub show_warning: bool,
    pub show_info: bool,
    pub sort_column: usize,
    pub sort_ascending: bool,
    pub timer: Option<TimerId>,
    pub pending_records: Vec<RecordRef>,
    pub pending_full: bool,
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
            toolbar_row: widgets.toolbar_row,
            collapsed_row: widgets.collapsed_row,
            collapsed: false,
            collapsed_output_open: false,
            panel_width: 0,
            custom_widths: false,
            all: Vec::new(),
            view: Arc::new(Vec::new()),
            show_error: true,
            show_warning: true,
            show_info: true,
            sort_column: 0,
            sort_ascending: true,
            timer: None,
            pending_records: Vec::new(),
            pending_full: false,
            generation: 0,
            last_full_ms: 0,
            last_incremental_us: 0,
            last_validate_us: 0,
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
        LinkLabel::new("Show problems")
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
            .style(bevel::ListViewStyle::Report)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .align(Align::Client)
            .small_images(severity_images())
            .column(Column::new("Severity").width(88))
            .column(Column::new("Code").width(132))
            .column(Column::new("Location").width(170))
            .column(Column::new("Message").width(360))
            .virtual_rows(0, |_| ListItem::new(""))
            .on_activate(|row| Msg::Problems(ProblemsMsg::Activate(row)))
            .on_column_click(|column| Msg::Problems(ProblemsMsg::SortBy(column)))
            .on_context_menu(|row, point| Msg::Problems(ProblemsMsg::ContextMenu { row, point })),
    );
    ProblemsWidgets {
        list,
        toolbar_row: row,
        collapsed_row,
        error_button,
        warning_button,
        info_button,
        collapse_button,
    }
}

/// Column widths for the Problems report: Severity, Code and Location stay
/// compact so Message gets the flexible remainder, even in the narrow dock
/// beside an open map. Location ellipsizes (the row tooltip carries the full
/// text).
fn problem_column_widths(total: i32) -> [i32; 4] {
    let available = (total - 24).max(260);
    let severity = if available < 620 { 72 } else { 96 };
    let code = if available < 620 {
        104
    } else if available < 900 {
        132
    } else {
        158
    };
    let location = if available < 620 {
        ((available * 18) / 100).clamp(84, 120)
    } else {
        ((available * 22) / 100).clamp(130, 220)
    };
    let message = (available - severity - code - location).max(80);
    [severity, code, location, message]
}

fn record_display_name(project: Option<&Project>, table: &str, key: &Key) -> Option<String> {
    project.map(|project| crate::tooltips::display_name(project, table, key))
}

fn location_text(project: Option<&Project>, problem: &Problem) -> String {
    match &problem.location {
        Location::Record { table, key, .. } => {
            record_display_name(project, table, key).unwrap_or_else(|| key.to_string())
        }
        Location::Attached {
            owner_table,
            owner_key,
            ..
        } => record_display_name(project, owner_table, owner_key)
            .unwrap_or_else(|| owner_key.to_string()),
        Location::Map { key, x, y, .. } => {
            let name = record_display_name(project, "maps", key).unwrap_or_else(|| key.to_string());
            match (x, y) {
                (Some(x), Some(y)) => format!("{name} ({x},{y})"),
                _ => name,
            }
        }
        Location::File { path } => path.clone(),
    }
}

/// A readable table label for messages that mention a table by its internal name.
fn table_display(table: &str) -> String {
    match table {
        "items" => "Items".to_owned(),
        "npcs" => "NPCs".to_owned(),
        "spells" => "Spells".to_owned(),
        "classes" => "Classes".to_owned(),
        "shops" => "Shops".to_owned(),
        "inns" => "Inns".to_owned(),
        "skill_masters" => "Skill Masters".to_owned(),
        "drops" => "Drops".to_owned(),
        "talk" => "Talk".to_owned(),
        "maps" => "Maps".to_owned(),
        "quests" => "Quests".to_owned(),
        "client_strings" | "strings" => "Client Strings".to_owned(),
        "help" | "help_pages" => "Help Pages".to_owned(),
        other => other.replace('_', " "),
    }
}

/// Resolves a backticked identifier in a validation message to a user-facing name:
/// map keys become map names, table names get their display titles, and keys that
/// match a project record get that record's name.
fn resolve_message_token(project: Option<&Project>, token: &str) -> String {
    let Some(project) = project else {
        return token.replace('_', " ");
    };
    if let Ok(key) = Key::new(token) {
        if project.map_documents.contains_key(&key) {
            let name = crate::tooltips::display_name(project, "maps", &key);
            if !name.trim().is_empty() {
                return name;
            }
        }
        // A record key used in a phrase such as "record `foo` does not exist".
        let mut found: Option<String> = None;
        for (table, records) in &project.tables {
            if records.contains_key(&key)
                && let Some(schema) = project.schema(table)
                && let Some(field) = schema.fields.iter().find(|field| field.role(&Role::Name))
                && let Some(record) = records.get(&key)
                && let Some(eostudio_core::record::Value::Str(name)) = record.get(&field.name)
                && !name.trim().is_empty()
            {
                if found.is_some() {
                    found = None;
                    break;
                }
                found = Some(name.clone());
            }
        }
        if let Some(name) = found {
            return name;
        }
        if project.schema(token).is_some() {
            return table_display(token);
        }
    } else if project.schema(token).is_some() {
        return table_display(token);
    }
    match token {
        "maps" | "items" | "npcs" | "spells" | "classes" | "shops" | "inns" | "drops" | "talk"
        | "quests" | "strings" | "help" | "schemas" => table_display(token),
        _ => token.replace('_', " "),
    }
}

/// Formats a validation message for the Problems panel without internal syntax: no
/// backticked keys, no `a..=b` ranges, and a capitalised first letter.
fn display_message(project: Option<&Project>, problem: &Problem) -> String {
    let raw = &problem.message;
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    let mut first = true;
    while let Some(ch) = chars.next() {
        if ch == '`' {
            let mut token = String::new();
            let mut closed = false;
            for next in chars.by_ref() {
                if next == '`' {
                    closed = true;
                    break;
                }
                token.push(next);
            }
            if closed {
                let resolved = resolve_message_token(project, &token);
                if first {
                    let mut resolved_chars = resolved.chars();
                    if let Some(ch) = resolved_chars.next() {
                        out.extend(ch.to_uppercase());
                        out.push_str(resolved_chars.as_str());
                    }
                    first = false;
                } else {
                    out.push_str(&resolved);
                }
                continue;
            }
            out.push('`');
            out.push_str(&token);
            continue;
        }
        if ch == '.' && chars.peek() == Some(&'.') {
            let mut look = chars.clone();
            look.next();
            if look.peek() == Some(&'=') {
                chars.next();
                chars.next();
                out.push('\u{2013}');
                continue;
            }
        }
        if first {
            out.extend(ch.to_uppercase());
            first = false;
        } else {
            out.push(ch);
        }
    }
    out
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
    };
    let message = display_message(project, problem);
    format!("{}|{}|{message}", problem.code, identity)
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
    for problem in problems {
        let key = problem_group_key(project, problem);
        if let Some((_, members)) = groups.iter_mut().find(|(existing, _)| *existing == key) {
            members.push(problem.clone());
        } else {
            groups.push((key, vec![problem.clone()]));
        }
    }
    groups
        .into_iter()
        .map(|(_, members)| {
            let first = members[0].clone();
            let count = members.len();
            let message = display_message(project, &first);
            let places: Vec<String> = members.iter().map(|p| place_text(project, p)).collect();
            let location = if count == 1 {
                location_text(project, &first)
            } else if let Location::Map { key, .. } = &first.location {
                let name =
                    record_display_name(project, "maps", key).unwrap_or_else(|| key.to_string());
                format!("{name} ({count} places)")
            } else {
                format!("{} ({count} places)", location_text(project, &first))
            };
            ProblemRow {
                problem: first.clone(),
                location,
                detail: first.location.to_string(),
                message,
                count,
                places,
                members,
            }
        })
        .collect()
}

fn counts(problems: &[Problem]) -> (usize, usize, usize) {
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
            1 => left.problem.code.cmp(right.problem.code),
            2 => left.location.cmp(&right.location),
            _ => left.problem.message.cmp(&right.problem.message),
        };
        let tie = left
            .location
            .cmp(&right.location)
            .then_with(|| {
                severity_rank(left.problem.severity).cmp(&severity_rank(right.problem.severity))
            })
            .then_with(|| left.problem.code.cmp(right.problem.code))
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
    ) {
        if let Some(timer) = self.problem_state.timer.take() {
            ui.kill_timer(timer);
        }
        self.problem_state.pending_records.clear();
        self.problem_state.pending_full = false;
        self.problem_state.generation = self.problem_state.generation.wrapping_add(1);
        self.problem_state.last_full_ms = validate_ms;
        self.problem_state.all = problems;
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all.clone();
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
        self.problem_state.all.clear();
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
        match message {
            ProblemsMsg::Validate => self.run_pending_validation(ui),
            ProblemsMsg::FullReady {
                token,
                problems,
                validate_ms,
                announce,
            } => {
                if token != self.problem_state.generation || self.open.is_none() {
                    return;
                }
                self.problem_state.last_full_ms = validate_ms;
                self.problem_state.all = problems;
                if let Some(open) = self.open.as_mut() {
                    open.problems = self.problem_state.all.clone();
                }
                self.refresh_problems_view(ui);
                self.sync_problem_status(ui);
                if announce {
                    let message = format!(
                        "Validated project: {} problem(s)",
                        self.problem_state.all.len()
                    );
                    status::set_message(ui, self.status, message.clone());
                    self.log_output(ui, message);
                }
            }
            ProblemsMsg::SetSeverity(severity, enabled) => {
                self.problem_state.set_severity_enabled(severity, enabled);
                self.refresh_problems_view(ui);
            }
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
                }
            }
            ProblemsMsg::PanelResized(width) => {
                self.problem_state.panel_width = width;
                if !self.problem_state.custom_widths {
                    let list = self.problem_state.list;
                    for (index, width) in problem_column_widths(width).into_iter().enumerate() {
                        ui[list].set_column_width(index, width);
                    }
                }
            }
            ProblemsMsg::ToggleCollapsed => self.toggle_problems_collapsed(ui),
        }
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
        let mut all = std::mem::take(&mut self.problem_state.all);
        validate::apply_incremental(&mut all, &update);
        self.problem_state.all = all;
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all.clone();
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
            status::set_message(ui, self.status, "Validating project...");
        }
        self.start_full_validation(ui, announce);
    }

    fn start_full_validation(&mut self, ui: &mut Ui<Msg>, announce: bool) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let token = self.problem_state.generation;
        if self.problem_state.last_full_ms > SLOW_FULL_VALIDATION_MS {
            let project = (*open.project).clone();
            let refs = open.refs.clone();
            ui.spawn(async move {
                let start = Instant::now();
                let problems = validate::validate(&project, &refs);
                let elapsed = start.elapsed().as_millis();
                let validate_ms = elapsed.min(u128::from(u64::MAX)) as u64;
                Msg::Problems(ProblemsMsg::FullReady {
                    token,
                    problems,
                    validate_ms,
                    announce,
                })
            });
            return;
        }
        let start = Instant::now();
        let problems = validate::validate(&open.project, &open.refs);
        let elapsed = start.elapsed();
        let validate_ms = elapsed.as_millis().min(u128::from(u64::MAX)) as u64;
        self.problem_state.last_full_ms = validate_ms;
        self.problem_state.last_validate_us = elapsed.as_micros();
        self.problem_state.all = problems;
        if let Some(open) = self.open.as_mut() {
            open.problems = self.problem_state.all.clone();
        }
        self.refresh_problems_view(ui);
        self.sync_problem_status(ui);
        if announce {
            let message = format!(
                "Validated project: {} problem(s)",
                self.problem_state.all.len()
            );
            status::set_message(ui, self.status, message.clone());
            self.log_output(ui, message);
        }
    }

    fn refresh_problems_view(&mut self, ui: &mut Ui<Msg>) {
        let project = self.open.as_ref().map(|open| open.project.as_ref());
        let filtered: Vec<Problem> = self
            .problem_state
            .all
            .iter()
            .filter(|problem| self.problem_state.severity_enabled(problem.severity))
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
            for (index, width) in problem_column_widths(width).into_iter().enumerate() {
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
                .subitem(entry.problem.code)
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

    fn refresh_problem_buttons(&mut self, ui: &mut Ui<Msg>) {
        let (errors, warnings, infos) = counts(&self.problem_state.all);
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
                .unwrap_or(crate::settings::PROBLEMS_DOCK_DEFAULT_HEIGHT);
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

    fn sync_problem_status(&mut self, ui: &mut Ui<Msg>) {
        status::set_problems(ui, self.status, &self.problem_state.all);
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
        ui[list].select(Some(row));
        let entry = self.problem_state.view[row].clone();
        let mut menu = Menu::new().item(MenuItem::new("&Go to").on_click(Msg::Problems(
            ProblemsMsg::ContextAction {
                row,
                action: ProblemAction::GoTo,
            },
        )));
        if entry.count > 1 {
            let mut places = Menu::new();
            for (index, place) in entry.places.iter().enumerate() {
                places = places.item(MenuItem::new(format!("{index}. {place}")).on_click(
                    Msg::Problems(ProblemsMsg::ContextAction {
                        row,
                        action: ProblemAction::GoToPlace(index),
                    }),
                ));
            }
            menu = menu.submenu(format!("Go to &Place ({})", entry.count), places);
        }
        menu = menu.item(MenuItem::new("&Copy message").on_click(Msg::Problems(
            ProblemsMsg::ContextAction {
                row,
                action: ProblemAction::CopyMessage,
            },
        )));
        ui.popup_menu(self.form, menu, client);
    }

    fn activate_problem_row(&mut self, ui: &mut Ui<Msg>, row: usize) {
        let Some(entry) = self.problem_state.view.get(row).cloned() else {
            return;
        };
        self.activate_problem(ui, &entry.problem);
    }

    fn activate_problem(&mut self, ui: &mut Ui<Msg>, problem: &Problem) {
        match &problem.location {
            Location::Map { key, x, y, .. } => {
                let tile = match (x, y) {
                    (Some(x), Some(y)) => Some((*x, *y)),
                    _ => None,
                };
                let key = key.clone();
                self.open_map_at(ui, &key, tile);
            }
            Location::File { path } => {
                let (file_part, line) = match path.rsplit_once(':') {
                    Some((file, line)) if line.chars().all(|ch| ch.is_ascii_digit()) => {
                        (file, line.parse::<u32>().unwrap_or(1))
                    }
                    _ => (path.as_str(), 1),
                };
                if let Some(relative) = file_part.strip_prefix("client/")
                    && self
                        .open
                        .as_ref()
                        .is_some_and(|open| open.project.client_files.contains_key(relative))
                {
                    let relative = relative.to_owned();
                    self.open_text_at(ui, &relative, line);
                } else if let Some(relative) = file_part.strip_prefix("quests/")
                    && let Some((stem, _extension)) = relative.rsplit_once('.')
                    && let Ok(key) = Key::new(stem)
                {
                    self.open_quest_at(ui, &key, Some(line), None);
                } else {
                    status::set_message(ui, self.status, path.clone());
                }
            }
            Location::Record { table, key, path } => {
                if table == "maps" {
                    let key = key.clone();
                    self.open_map_at(ui, &key, None);
                    return;
                }
                let doc = DocKey::Record {
                    table: table.clone(),
                    key: key.clone(),
                };
                self.open_document(doc.clone(), ui);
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
                self.open_document(doc.clone(), ui);
                let full = if path.as_str().is_empty() {
                    format!("{table}[{index}]")
                } else {
                    format!("{table}[{index}].{}", path.as_str())
                };
                self.focus_problem_field(ui, &doc, &FieldPath::new(full));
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
        for total in [540, 620, 760, 1100, 1660] {
            let widths = problem_column_widths(total);
            let available = (total - 24).max(260);
            assert_eq!(
                widths.iter().sum::<i32>(),
                available,
                "total {total}: {widths:?}"
            );
            assert!(
                widths[3] >= widths[2] * 2,
                "total {total}: Message {widths:?} gets the flexible width while Location ellipsizes"
            );
            let location_cap = if total < 620 { 120 } else { 220 };
            assert!(
                widths[2] <= location_cap,
                "total {total}: Location stays compact: {widths:?}"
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
