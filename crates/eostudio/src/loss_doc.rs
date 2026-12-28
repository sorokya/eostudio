//! The report document tab: plain categories grouped by severity, readable
//! records and fields, drop odds as percentages, technical details in the
//! detail pane/tooltip, migration scripts with an "Open folder" link, and a
//! "Save Report…" button.

use bevel::{
    Align, Anchors, Bevel, Button, Canvas, Column, FileDialog, FileDialogOptions, FileDialogResult,
    FileFilter, FileView, Handle, Label, LinkLabel, ListGroup, ListItem, ListView, ListViewStyle,
    Memo, Panel, Ui,
};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_formats::loss::{LossEntry, LossReport, LossSeverity};
use std::collections::BTreeMap;

use crate::app::App;
use crate::dialogs::messages::{LossContent, LossLink, MigrationInfo, WorkMsg};
use crate::documents::{DocKey, Document};
use crate::msg::Msg;
use crate::shell::status;

/// One row of the loss list. Entries are the only selectable rows; file/table
/// headings are native list groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossRowData {
    #[allow(dead_code)] // kept for tests/callers that inspect the row model
    Group {
        label: String,
        count: usize,
    },
    Entry {
        entry: usize,
    },
}

/// A sortable column of the loss table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossColumn {
    Severity,
    Record,
    Field,
    Change,
}

impl LossColumn {
    fn caption(self) -> &'static str {
        match self {
            Self::Severity => "Severity",
            Self::Record => "Record",
            Self::Field => "Field",
            Self::Change => "Change",
        }
    }

    fn width(self, with_severity: bool) -> i32 {
        match self {
            Self::Severity => 72,
            Self::Record => {
                if with_severity {
                    210
                } else {
                    230
                }
            }
            Self::Field => {
                if with_severity {
                    140
                } else {
                    160
                }
            }
            Self::Change => {
                if with_severity {
                    200
                } else {
                    240
                }
            }
        }
    }
}

/// One header label whose width follows the document width.
#[derive(Debug, Clone, Copy)]
pub struct HeaderLabel {
    pub handle: Handle<Label>,
    pub x: i32,
    pub y: i32,
    pub height: i32,
    pub right_pad: i32,
}

/// Widgets and state of the Loss report document.
#[derive(Debug)]
pub struct LossDoc {
    pub list: Handle<ListView<Msg>>,
    pub summary: Handle<Label>,
    pub export_button: Handle<Button<Msg>>,
    pub migration_links: Vec<Handle<LinkLabel<Msg>>>,
    pub migration_link_ys: Vec<i32>,
    pub header_labels: Vec<HeaderLabel>,
    pub detail_label: Handle<Label>,
    pub content: LossContent,
    pub rows: Vec<LossRowData>,
    /// Native group headings: `(title, entry count)` in display order.
    pub groups: Vec<(String, usize)>,
    /// Columns shown, in order. Severity is hidden when every entry has the same severity.
    pub columns: Vec<LossColumn>,
    /// Display labels for each report issue's Record column.
    pub record_labels: Vec<String>,
    /// Plain category, field and change labels for each report issue.
    pub categories: Vec<String>,
    pub field_labels: Vec<String>,
    pub changes: Vec<String>,
    pub sort_column: usize,
    pub sort_ascending: bool,
    pub exported_json: Option<String>,
    /// Import summary lines (linked, replaced/kept, losses), when this is an Import Report.
    #[allow(dead_code)] // read by report tests
    pub import_lines: Option<Handle<Label>>,
    /// Link that expands the skipped-files list.
    pub skipped_link: Option<Handle<LinkLabel<Msg>>>,
    /// Panel holding the skipped-files list, hidden until expanded.
    pub skipped_panel: Option<Handle<Panel>>,
    /// Report list of skipped files and reasons.
    pub skipped_list: Option<Handle<ListView<Msg>>>,
    /// Link that expands the raw import notes (counts and file details).
    pub details_link: Option<Handle<LinkLabel<Msg>>>,
    /// Panel holding the raw import notes, hidden until expanded.
    pub details_panel: Option<Handle<Panel>>,
    /// Read-only memo with the raw import notes.
    #[allow(dead_code)] // read by report tests
    pub details_memo: Option<Handle<Memo<Msg>>>,
    pub skipped_expanded: bool,
    pub details_expanded: bool,
}

fn group_key(entry: &LossEntry) -> (u8, String) {
    let category = crate::display::loss_category(entry);
    (severity_rank(entry.severity), category)
}

fn severity_rank(severity: LossSeverity) -> u8 {
    match severity {
        LossSeverity::Error => 0,
        LossSeverity::Warning => 1,
        LossSeverity::Loss => 2,
        LossSeverity::Info => 3,
    }
}

fn severity_label(severity: LossSeverity) -> &'static str {
    match severity {
        LossSeverity::Error => "Error",
        LossSeverity::Warning => "Warning",
        LossSeverity::Loss => "Loss",
        LossSeverity::Info => "Info",
    }
}

fn severity_label_from_rank(rank: u8) -> &'static str {
    match rank {
        0 => "Error",
        1 => "Warning",
        2 => "Loss",
        _ => "Info",
    }
}

fn columns_for(report: &LossReport) -> Vec<LossColumn> {
    let mixed = report.issues.first().is_some_and(|first| {
        report
            .issues
            .iter()
            .any(|issue| issue.severity != first.severity)
    });
    let mut columns = Vec::new();
    if mixed {
        columns.push(LossColumn::Severity);
    }
    columns.extend([LossColumn::Record, LossColumn::Field, LossColumn::Change]);
    columns
}

fn sort_groups(doc: &LossDoc, groups: &mut [(String, Vec<usize>)], ascending: bool) {
    let column = doc
        .columns
        .get(doc.sort_column)
        .copied()
        .unwrap_or(LossColumn::Record);
    let report = &doc.content.report;
    for (_, indices) in groups.iter_mut() {
        indices.sort_by(|left, right| {
            let left_entry = &report.issues[*left];
            let right_entry = &report.issues[*right];
            let order = match column {
                LossColumn::Severity => {
                    severity_rank(left_entry.severity).cmp(&severity_rank(right_entry.severity))
                }
                LossColumn::Record => doc
                    .record_labels
                    .get(*left)
                    .map(String::as_str)
                    .unwrap_or("")
                    .cmp(
                        doc.record_labels
                            .get(*right)
                            .map(String::as_str)
                            .unwrap_or(""),
                    ),
                LossColumn::Field => doc
                    .field_labels
                    .get(*left)
                    .map(String::as_str)
                    .unwrap_or("")
                    .cmp(
                        doc.field_labels
                            .get(*right)
                            .map(String::as_str)
                            .unwrap_or(""),
                    ),
                LossColumn::Change => doc
                    .changes
                    .get(*left)
                    .map(String::as_str)
                    .unwrap_or("")
                    .cmp(doc.changes.get(*right).map(String::as_str).unwrap_or("")),
            };
            let order = order.then_with(|| left.cmp(right));
            if ascending { order } else { order.reverse() }
        });
    }
}

fn mixed_severity(report: &LossReport) -> bool {
    report.issues.first().is_some_and(|first| {
        report
            .issues
            .iter()
            .any(|issue| issue.severity != first.severity)
    })
}

impl LossDoc {
    fn group_entries(&self) -> Vec<(String, Vec<usize>)> {
        let mut map: BTreeMap<(u8, String), Vec<usize>> = BTreeMap::new();
        for (index, entry) in self.content.report.issues.iter().enumerate() {
            map.entry(group_key(entry)).or_default().push(index);
        }
        let mixed = mixed_severity(&self.content.report);
        map.into_iter()
            .map(|((severity, category), entries)| {
                let label = if mixed {
                    format!("{} \u{2014} {category}", severity_label_from_rank(severity))
                } else {
                    category
                };
                (label, entries)
            })
            .collect()
    }

    pub(crate) fn rebuild_rows(&mut self) {
        let mut groups = self.group_entries();
        sort_groups(self, &mut groups, self.sort_ascending);
        let mut rows = Vec::new();
        let mut headings = Vec::new();
        for (label, entries) in groups {
            headings.push((format!("{label} ({})", entries.len()), entries.len()));
            for entry in entries {
                rows.push(LossRowData::Entry { entry });
            }
        }
        self.rows = rows;
        self.groups = headings;
    }

    fn record_cell(&self, entry: usize, issue: &LossEntry) -> String {
        let record_label = self
            .record_labels
            .get(entry)
            .cloned()
            .unwrap_or_else(|| crate::display::loss_record_name(None, issue, &issue.record));
        match issue.line {
            Some(line) if !record_label.is_empty() => format!("{record_label} (line {line})"),
            Some(line) => format!("line {line}"),
            None => record_label,
        }
    }

    fn cell_text(&self, entry: usize, issue: &LossEntry, column: LossColumn) -> String {
        match column {
            LossColumn::Severity => severity_label(issue.severity).to_owned(),
            LossColumn::Record => self.record_cell(entry, issue),
            LossColumn::Field => self.field_labels.get(entry).cloned().unwrap_or_default(),
            LossColumn::Change => self.changes.get(entry).cloned().unwrap_or_default(),
        }
    }

    fn item_for(&self, row: &LossRowData) -> ListItem {
        let LossRowData::Entry { entry } = row else {
            return ListItem::new("");
        };
        let Some(issue) = self.content.report.issues.get(*entry) else {
            return ListItem::new("");
        };
        let cells: Vec<String> = self
            .columns
            .iter()
            .map(|column| self.cell_text(*entry, issue, *column))
            .collect();
        let mut item = ListItem::new(cells.first().cloned().unwrap_or_default());
        for cell in cells.into_iter().skip(1) {
            item = item.subitem(cell);
        }
        item.hint(self.detail_text(*entry))
    }

    /// Full, readable text for one entry, shown in the detail pane and tooltip.
    /// Technical details (codes, file names, raw values) live at the bottom.
    pub fn detail_text(&self, entry: usize) -> String {
        let Some(issue) = self.content.report.issues.get(entry) else {
            return String::new();
        };
        let category = self
            .categories
            .get(entry)
            .cloned()
            .unwrap_or_else(|| crate::display::loss_category(issue));
        let record = self
            .record_labels
            .get(entry)
            .cloned()
            .unwrap_or_else(|| crate::display::loss_record_name(None, issue, &issue.record));
        let field = self.field_labels.get(entry).cloned().unwrap_or_default();
        let change = self.changes.get(entry).cloned().unwrap_or_default();
        let mut text = format!("{category} \u{00b7} {record}");
        if !field.is_empty() {
            text.push_str(&format!(" \u{00b7} {field}"));
        }
        if !change.is_empty() {
            text.push_str(&format!("\nChange: {change}"));
        }
        text.push('\n');
        text.push_str(&issue.detail);
        text.push_str("\nTechnical details\n");
        text.push_str(&format!(
            "Code: {} \u{00b7} Severity: {} \u{00b7} File: {}",
            issue.code,
            severity_label(issue.severity),
            if issue.file.is_empty() {
                "(none)"
            } else {
                &issue.file
            }
        ));
        if !issue.table.is_empty() {
            text.push_str(&format!(" \u{00b7} Table: {}", issue.table));
        }
        if !issue.field.is_empty() && issue.table == "formulas" {
            text.push_str(&format!(" \u{00b7} Field: {}", issue.field));
        }
        if !issue.old.is_empty() || !issue.new.is_empty() {
            text.push_str(&format!("\nBefore: {}   After: {}", issue.old, issue.new));
        }
        text
    }

    fn refresh_detail(&self, ui: &mut Ui<Msg>, selected: Option<usize>) {
        let text = match selected.and_then(|row| self.rows.get(row)) {
            Some(LossRowData::Entry { entry }) => self.detail_text(*entry),
            _ => "Select an entry to see its full details.".to_owned(),
        };
        ui[self.detail_label].set_caption(text);
    }

    fn refresh_list(&mut self, ui: &mut Ui<Msg>) {
        self.rebuild_rows();
        let items: Vec<ListItem> = self.rows.iter().map(|row| self.item_for(row)).collect();
        ui[self.list].set_items(items);
        let groups: Vec<ListGroup> = self
            .groups
            .iter()
            .map(|(title, count)| ListGroup::new(title.clone()).items(*count))
            .collect();
        ui[self.list].set_groups(groups);
        ui[self.list].set_sort_indicator(Some((self.sort_column, self.sort_ascending)));
        let selected = ui[self.list].selection();
        self.refresh_detail(ui, selected);
    }

    /// Lays out the header widgets and stretches the Detail column for the current width.
    pub(crate) fn apply_width(&mut self, ui: &mut Ui<Msg>, width: i32) {
        let width = width.max(320);
        let export_w = 146;
        let export_x = width - 14 - export_w;
        ui[self.export_button].set_bounds(export_x, 8, export_w, 23);
        let summary_w = (export_x - 10 - 12).max(80);
        ui[self.summary].set_bounds(10, 6, summary_w, 32);
        for label in &self.header_labels {
            let label_w = (width - label.right_pad - label.x).max(60);
            ui[label.handle].set_bounds(label.x, label.y, label_w, label.height);
        }
        for (link, y) in self
            .migration_links
            .iter()
            .zip(self.migration_link_ys.iter())
        {
            ui[*link].set_bounds(width - 14 - 120, *y, 120, 16);
        }
        ui[self.detail_label].set_bounds(10, 6, (width - 20).max(100), 94);
        if let Some(list) = self.skipped_list {
            let skipped_rows = self
                .content
                .import
                .as_ref()
                .map_or(0, |import| import.skipped.len());
            let usable = crate::list_style::report_usable_width(ui, list, width, skipped_rows + 1);
            let file_w = (usable / 4).clamp(120, 260);
            let reason_w = (usable - file_w).max(160);
            ui[list].set_column_width(0, file_w);
            ui[list].set_column_width(1, reason_w);
        }
        let with_severity = self.columns.contains(&LossColumn::Severity);
        let mut fixed = 0;
        for (index, column) in self.columns.iter().enumerate() {
            if *column != LossColumn::Change {
                let w = column.width(with_severity);
                fixed += w;
                ui[self.list].set_column_width(index, w);
            }
        }
        if let Some(index) = self
            .columns
            .iter()
            .position(|column| *column == LossColumn::Change)
        {
            let rows = self.rows.len() + self.groups.len();
            let usable = crate::list_style::report_usable_width(ui, self.list, width, rows);
            let change_w = (usable - fixed).max(160);
            ui[self.list].set_column_width(index, change_w);
        }
    }
}

fn loss_record_label(project: Option<&Project>, issue: &LossEntry) -> String {
    crate::display::loss_record_name(project, issue, &issue.record)
}

fn count_word(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn report_summary_text(heading: &str, report: &LossReport) -> String {
    if report.is_empty() {
        return format!("{heading} \u{2014} no changes");
    }
    let mut counts = Vec::new();
    if report.summary.dropped > 0 {
        counts.push(format!("{} removed", report.summary.dropped));
    }
    if report.summary.approximated > 0 {
        counts.push(format!("{} approximated", report.summary.approximated));
    }
    if report.summary.normalised > 0 {
        counts.push(format!("{} adjusted", report.summary.normalised));
    }
    if report.summary.defaulted > 0 {
        counts.push(format!("{} defaulted", report.summary.defaulted));
    }
    format!(
        "{heading} \u{2014} {}: {}. Double-click an entry to open its record.",
        count_word(report.summary.total, "change", "changes"),
        counts.join(", ")
    )
}

/// Builds the Loss report document body into `root`.
pub fn build_loss_document(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    content: LossContent,
    key: &DocKey,
    project: Option<&Project>,
) -> LossDoc {
    let report = content.report.clone();
    let notes = content.notes.clone();
    let migrations = content.migrations.clone();
    let heading = content.heading.clone();
    let import = content.import.clone();
    let import_lines_text = import.as_ref().map(|import| {
        let loss_line = if report.is_empty() {
            "Nothing was lost.".to_owned()
        } else {
            format!(
                "Losses: {} listed below.",
                count_word(report.summary.total, "change", "changes")
            )
        };
        format!("{}\n{}\n{loss_line}", import.linked, import.conflicts)
    });
    let import_lines_height = if import.is_some() { 52 } else { 0 };
    let import_links_height = if import.is_some() { 20 } else { 0 };
    let note_lines = notes.len() as i32;
    let notes_height = if import.is_some() || notes.is_empty() {
        0
    } else {
        (note_lines * 16 + 8).clamp(20, 74)
    };
    let migrations_height = if migrations.is_empty() {
        0
    } else {
        16 + migrations.len() as i32 * 20
    };
    let header_height = if import.is_some() {
        40 + import_lines_height + import_links_height + 8
    } else {
        44 + notes_height + migrations_height + if migrations.is_empty() { 4 } else { 10 }
    };
    let header = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 860, header_height),
    );
    let summary_text = match &import {
        Some(import) => format!("{heading} \u{2014} {}", import.incoming_sentence()),
        None => report_summary_text(&heading, &report),
    };
    let summary = ui.add(
        header,
        Label::new(summary_text)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(10, 6, 670, 32)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    let export_button = ui.add(
        header,
        Button::new("Save &Report\u{2026}")
            .bounds(700, 8, 146, 23)
            .anchors(Anchors::RIGHT | Anchors::TOP)
            .on_click(Msg::Work(WorkMsg::LossExportJson)),
    );
    let mut y = 40;
    let mut header_labels = Vec::new();
    let mut import_lines = None;
    let mut skipped_link = None;
    let mut details_link = None;
    if let Some(text) = import_lines_text {
        let label = ui.add(
            header,
            Label::new(text)
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(10, y, 840, import_lines_height)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        header_labels.push(HeaderLabel {
            handle: label,
            x: 10,
            y,
            height: import_lines_height,
            right_pad: 10,
        });
        import_lines = Some(label);
        y += import_lines_height;
    } else if !notes.is_empty() {
        let notes_text = notes.join("\n");
        let label = ui.add(
            header,
            Label::new(notes_text)
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(10, y, 840, notes_height)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        header_labels.push(HeaderLabel {
            handle: label,
            x: 10,
            y,
            height: notes_height,
            right_pad: 10,
        });
        y += notes_height;
    }
    if let Some(import) = &import {
        let mut link_x = 10;
        if !import.skipped.is_empty() {
            let link = ui.add(
                header,
                LinkLabel::new(format!("Show skipped files ({})", import.skipped.len()))
                    .bounds(link_x, y, 190, 16)
                    .hint("Show the files that were skipped and why")
                    .on_click(Msg::Work(WorkMsg::LossToggleSkipped)),
            );
            skipped_link = Some(link);
            link_x += 200;
        }
        let link = ui.add(
            header,
            LinkLabel::new("Show details")
                .bounds(link_x, y, 150, 16)
                .hint("Show raw counts and import notes")
                .on_click(Msg::Work(WorkMsg::LossToggleDetails)),
        );
        details_link = Some(link);
        y += 18;
    }
    let mut migration_links = Vec::new();
    let mut migration_link_ys = Vec::new();
    if !migrations.is_empty() {
        let heading = ui.add(
            header,
            Label::new("Migration Scripts:")
                .show_accel_char(false)
                .bold(true)
                .bounds(10, y, 300, 14),
        );
        header_labels.push(HeaderLabel {
            handle: heading,
            x: 10,
            y,
            height: 14,
            right_pad: 10,
        });
        y += 16;
        for migration in &migrations {
            let label = format!(
                "{} ({}, {})",
                migration.path, migration.schema, migration.engine
            );
            let label_handle = ui.add(
                header,
                Label::new(label.clone())
                    .show_accel_char(false)
                    .bounds(18, y, 640, 16)
                    .hint(label)
                    .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
            );
            header_labels.push(HeaderLabel {
                handle: label_handle,
                x: 18,
                y,
                height: 16,
                right_pad: 148,
            });
            let link = ui.add(
                header,
                LinkLabel::new("Open Folder")
                    .bounds(720, y, 120, 16)
                    .hint(format!("Open {}", migration.output_dir))
                    .anchors(Anchors::RIGHT | Anchors::TOP)
                    .on_click(Msg::Work(WorkMsg::LossOpenFolder(
                        migration.output_dir.clone(),
                    ))),
            );
            migration_links.push(link);
            migration_link_ys.push(y);
            y += 20;
        }
    }

    let mut skipped_panel = None;
    let mut skipped_list = None;
    let mut details_panel = None;
    let mut details_memo = None;
    if let Some(import) = &import {
        if !import.skipped.is_empty() {
            let rows = import.skipped.len().min(4) as i32;
            // One header row plus up to four visible rows; the list scrolls for more.
            let panel_height = 20 + rows * crate::list_style::TEXT_ROW_HEIGHT;
            let panel = ui.add(
                root,
                Panel::new()
                    .bevel_outer(Bevel::None)
                    .align(Align::Client)
                    .visible(false)
                    .bounds(0, 0, 860, panel_height.max(160)),
            );
            let list = ui.add(
                panel,
                ListView::new()
                    .accessible_name("Skipped files")
                    .style(ListViewStyle::Report)
                    .row_height(crate::list_style::TEXT_ROW_HEIGHT)
                    .row_select(false)
                    .show_header(true)
                    .align(Align::Client)
                    .column(Column::new("File").width(240))
                    .column(Column::new("Reason").width(520)),
            );
            let items: Vec<ListItem> = import
                .skipped
                .iter()
                .map(|item| ListItem::new(item.name.clone()).subitem(item.reason.clone()))
                .collect();
            ui[list].set_items(items);
            skipped_panel = Some(panel);
            skipped_list = Some(list);
        }
        let panel = ui.add(
            root,
            Panel::new()
                .bevel_outer(Bevel::Lowered)
                .align(Align::Bottom)
                .visible(false)
                .bounds(0, 0, 860, 120),
        );
        let details_text = notes.join("\n");
        let memo = ui.add(
            panel,
            Memo::new(details_text)
                .read_only(true)
                .accessible_name("Import details")
                .bounds(4, 4, 852, 112)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP | Anchors::BOTTOM),
        );
        details_panel = Some(panel);
        details_memo = Some(memo);
    }

    let empty_report = report.is_empty();
    let detail_panel = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Bottom)
            .visible(!empty_report)
            .bounds(0, 0, 860, 108),
    );
    let detail_label = ui.add(
        detail_panel,
        Label::new("Select an entry to see its full details.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(10, 6, 840, 94)
            .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
    );
    // A transparent resize probe reports the document width so the header
    // follows dock and window resizes.
    ui.add(
        root,
        Canvas::new()
            .align(Align::Client)
            .on_resize(|size| Msg::Work(WorkMsg::LossResize { width: size.width })),
    );
    let columns = columns_for(&report);
    let with_severity = columns.contains(&LossColumn::Severity);
    let mut list_view = ListView::new()
        .style(ListViewStyle::Report)
        .row_height(crate::list_style::TEXT_ROW_HEIGHT)
        .row_select(true)
        .show_header(true)
        .visible(!empty_report)
        .align(Align::Client)
        .bounds(0, 0, 0, 0)
        .on_change(|row| Msg::Work(WorkMsg::LossSelect(row.unwrap_or(usize::MAX))))
        .on_activate(|row| Msg::Work(WorkMsg::LossActivate(row)))
        .on_column_click(|column| Msg::Work(WorkMsg::LossSort(column)));
    for column in &columns {
        list_view =
            list_view.column(Column::new(column.caption()).width(column.width(with_severity)));
    }
    let list = ui.add(root, list_view);
    let record_labels: Vec<String> = content
        .report
        .issues
        .iter()
        .map(|issue| loss_record_label(project, issue))
        .collect();
    let categories: Vec<String> = content
        .report
        .issues
        .iter()
        .map(crate::display::loss_category)
        .collect();
    let field_labels: Vec<String> = content
        .report
        .issues
        .iter()
        .map(|issue| {
            let label = crate::display::loss_field_label(project, issue);
            if label.is_empty() {
                crate::display::loss_action_word(issue.action).to_owned()
            } else {
                label
            }
        })
        .collect();
    let changes: Vec<String> = content
        .report
        .issues
        .iter()
        .map(crate::display::loss_change_text)
        .collect();
    let mut doc = LossDoc {
        list,
        summary,
        export_button,
        migration_links,
        migration_link_ys,
        header_labels,
        detail_label,
        content,
        rows: Vec::new(),
        groups: Vec::new(),
        columns,
        record_labels,
        categories,
        field_labels,
        changes,
        sort_column: 0,
        sort_ascending: true,
        exported_json: None,
        import_lines,
        skipped_link,
        skipped_panel,
        skipped_list,
        details_link,
        details_panel,
        details_memo,
        skipped_expanded: false,
        details_expanded: false,
    };
    doc.apply_width(ui, 860);
    doc.refresh_list(ui);
    // The summary label is kept for tests and headers; the document key is
    // unused after construction but ties the layout to the panel id.
    let _ = key;
    doc
}

/// Opens (or replaces) the single Loss report tab with `content`.
pub(crate) fn open_loss_report(app: &mut App, ui: &mut Ui<Msg>, content: LossContent) {
    let key = DocKey::LossReport;
    let title = if content.heading.starts_with("Export") {
        "Export Report"
    } else if content.heading.starts_with("Build") {
        "Build Report"
    } else if content.heading.starts_with("Import") {
        "Import Report"
    } else {
        "Report"
    };
    let id = key.panel_id();
    let position = app.documents.iter().position(|doc| doc.key == key);
    if let Some(index) = position {
        let old = app.documents.remove(index);
        ui.remove_panel(old.panel);
    }
    let (panel, root) = ui.dock_document(
        app.dock,
        bevel::DockPanel::new(title).id(id),
        Panel::new().bevel_outer(Bevel::None),
    );
    let project = app
        .open
        .as_ref()
        .map(|open| std::sync::Arc::clone(&open.project));
    let loss = {
        let content_for_build = content.clone();
        build_loss_document(ui, root, content_for_build, &key, project.as_deref())
    };
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.loss = Some(loss);
    let insert_at = position
        .unwrap_or(app.documents.len())
        .min(app.documents.len());
    app.documents.insert(insert_at, document);
    ui.activate_panel(panel);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let (has_loss_list, list, import_link) = app
        .documents
        .iter()
        .find(|doc| doc.key == key)
        .and_then(|doc| doc.loss.as_ref())
        .map(|loss| {
            (
                !loss.content.report.is_empty(),
                loss.list,
                loss.skipped_link.or(loss.details_link),
            )
        })
        .unwrap_or_else(|| unreachable!("the report document was just inserted"));
    if has_loss_list {
        ui.focus(list);
    } else if let Some(link) = import_link {
        ui.focus(link);
    }
    app.log_output(ui, format!("Opened {title}"));
    status::set_message(ui, app.status, format!("Opened {title}"));
}

impl App {
    pub(crate) fn handle_loss_message(&mut self, ui: &mut Ui<Msg>, message: WorkMsg) {
        match message {
            WorkMsg::LossSort(column) => {
                let Some(loss) = self.loss_doc_mut() else {
                    return;
                };
                if loss.sort_column == column {
                    loss.sort_ascending = !loss.sort_ascending;
                } else {
                    loss.sort_column = column.min(loss.columns.len().saturating_sub(1));
                    loss.sort_ascending = true;
                }
                loss.refresh_list(ui);
            }
            WorkMsg::LossSelect(row) => {
                let Some(loss) = self.loss_doc_mut() else {
                    return;
                };
                let selected = (row < loss.rows.len()).then_some(row);
                loss.refresh_detail(ui, selected);
            }
            WorkMsg::LossResize { width } => {
                let Some(loss) = self.loss_doc_mut() else {
                    return;
                };
                loss.apply_width(ui, width);
            }
            WorkMsg::LossActivate(row) => self.activate_loss_row(ui, row),
            WorkMsg::LossExportJson => self.open_loss_export_dialog(ui),
            WorkMsg::LossFileDialogAction(action) => {
                if let Some(dialog) = self.loss_file_dialog.as_mut() {
                    dialog.handle(action, ui);
                }
            }
            WorkMsg::LossFileDialogResult(result) => {
                self.loss_file_dialog = None;
                if let FileDialogResult::Save { path, .. } = result {
                    self.save_loss_json(ui, &path);
                }
            }
            WorkMsg::LossOpenFolder(path) => self.open_folder(ui, &path),
            WorkMsg::LossToggleSkipped => {
                let Some(loss) = self.loss_doc_mut() else {
                    return;
                };
                loss.skipped_expanded = !loss.skipped_expanded;
                let expanded = loss.skipped_expanded;
                if let Some(panel) = loss.skipped_panel {
                    ui[panel].set_visible(expanded);
                }
                if let Some(link) = loss.skipped_link {
                    let count = loss
                        .content
                        .import
                        .as_ref()
                        .map_or(0, |import| import.skipped.len());
                    let caption = if expanded {
                        "Hide skipped files".to_owned()
                    } else {
                        format!("Show skipped files ({count})")
                    };
                    ui[link].set_caption(caption);
                }
                ui.relayout(self.form);
            }
            WorkMsg::LossToggleDetails => {
                let Some(loss) = self.loss_doc_mut() else {
                    return;
                };
                loss.details_expanded = !loss.details_expanded;
                let expanded = loss.details_expanded;
                if let Some(panel) = loss.details_panel {
                    ui[panel].set_visible(expanded);
                }
                if let Some(link) = loss.details_link {
                    ui[link].set_caption(if expanded {
                        "Hide details"
                    } else {
                        "Show details"
                    });
                }
                ui.relayout(self.form);
            }
            _ => {}
        }
    }

    fn loss_doc_mut(&mut self) -> Option<&mut LossDoc> {
        self.documents
            .iter_mut()
            .find(|document| document.key == DocKey::LossReport)
            .and_then(|document| document.loss.as_mut())
    }

    fn save_loss_json(&mut self, ui: &mut Ui<Msg>, path: &str) {
        let Some(report) = self.loss_doc_mut().map(|loss| loss.content.report.clone()) else {
            return;
        };
        let mut text = report.to_json();
        text.push('\n');
        match std::fs::write(path, text) {
            Ok(()) => {
                if let Some(loss) = self.loss_doc_mut() {
                    loss.exported_json = Some(path.to_owned());
                }
                self.log_output(ui, format!("Exported loss report to {path}"));
                status::set_message(ui, self.status, format!("Exported loss report to {path}"));
            }
            Err(error) => {
                let text = format!("Could not write loss report {path}: {error}");
                self.log_output(ui, text.clone());
                status::set_message(ui, self.status, "Could not export loss report");
            }
        }
    }

    fn open_loss_export_dialog(&mut self, ui: &mut Ui<Msg>) {
        if self.loss_file_dialog.is_some() {
            return;
        }
        let mut options = FileDialogOptions::new()
            .title("Save Report")
            .view(FileView::Details)
            .initial_name("loss-report.json")
            .filters([
                FileFilter::new("JSON report (*.json)", ["*.json"]),
                FileFilter::new("All files (*.*)", ["*.*"]),
            ]);
        let initial = self.settings.default_export_folder.trim();
        if !initial.is_empty() && std::path::Path::new(initial).is_dir() {
            options = options.initial_dir(initial.to_owned());
        }
        self.loss_file_dialog = Some(FileDialog::save(
            ui,
            self.form,
            options,
            Box::new(bevel::StdFileSystem::new()),
            |action| Msg::Work(WorkMsg::LossFileDialogAction(action)),
            |result| Msg::Work(WorkMsg::LossFileDialogResult(result)),
        ));
    }

    fn activate_loss_row(&mut self, ui: &mut Ui<Msg>, row: usize) {
        let Some(entry) = self
            .loss_doc_mut()
            .and_then(|loss| match loss.rows.get(row)? {
                LossRowData::Entry { entry } => loss.content.report.issues.get(*entry).cloned(),
                LossRowData::Group { .. } => None,
            })
        else {
            return;
        };
        let link = self
            .open
            .as_ref()
            .map(|open| resolve_loss_link(&open.project, &entry))
            .unwrap_or(LossLink::None);
        match link {
            LossLink::Record { table, key } => {
                if let Ok(key) = Key::new(key) {
                    if table == "maps" {
                        self.open_map_at_preview(ui, &key, None);
                    } else {
                        self.open_document_preview(DocKey::Record { table, key }, ui);
                    }
                }
            }
            LossLink::Map { key } => {
                if let Ok(key) = Key::new(key) {
                    self.open_map_at_preview(ui, &key, None);
                }
            }
            LossLink::Quest { key, line } => {
                if let Ok(key) = Key::new(key) {
                    self.open_quest_at_preview(ui, &key, line, None);
                }
            }
            LossLink::Text { file, line } => {
                self.open_text_at_preview(ui, &file, line);
            }
            LossLink::None => {
                status::set_message(
                    ui,
                    self.status,
                    "This loss entry has no project item to open",
                );
            }
        }
    }

    pub(crate) fn open_folder(&mut self, ui: &mut Ui<Msg>, path: &str) {
        self.build_state.last_opened_folder = Some(path.to_owned());
        self.log_output(ui, format!("Open folder: {path}"));
        status::set_message(ui, self.status, format!("Open folder: {path}"));
        #[cfg(not(test))]
        {
            let result = if cfg!(target_os = "windows") {
                std::process::Command::new("explorer").arg(path).spawn()
            } else if cfg!(target_os = "macos") {
                std::process::Command::new("open").arg(path).spawn()
            } else {
                std::process::Command::new("xdg-open").arg(path).spawn()
            };
            if let Err(error) = result {
                self.log_output(ui, format!("Could not open folder: {error}"));
            }
        }
    }
}

/// Resolves a loss entry to the project record, map, quest source or client
/// text line it points at.
pub fn resolve_loss_link(project: &Project, entry: &LossEntry) -> LossLink {
    let record_key = Key::new(entry.record.clone()).ok();
    if !entry.table.is_empty()
        && let Some(key) = record_key.clone()
    {
        match entry.table.as_str() {
            "maps" if project.map_documents.contains_key(&key) => {
                return LossLink::Map {
                    key: key.into_string(),
                };
            }
            "quests" if project.quests.contains_key(&key) => {
                return LossLink::Quest {
                    key: key.into_string(),
                    line: entry.line,
                };
            }
            table => {
                if let Some(schema) = project.schema(table) {
                    if schema.attach_to.is_some() {
                        if let Some(attachment) = &schema.attach_to
                            && project
                                .tables
                                .get(&attachment.table)
                                .is_some_and(|records| records.contains_key(&key))
                        {
                            return LossLink::Record {
                                table: attachment.table.clone(),
                                key: key.into_string(),
                            };
                        }
                    } else if project
                        .tables
                        .get(table)
                        .is_some_and(|records| records.contains_key(&key))
                    {
                        return LossLink::Record {
                            table: table.to_owned(),
                            key: key.into_string(),
                        };
                    }
                }
            }
        }
    }
    if !entry.file.is_empty() {
        let file = entry.file.replace('\\', "/");
        let line = entry.line.unwrap_or(1);
        let relative = file.strip_prefix("client/").unwrap_or(&file);
        if project.client_files.contains_key(relative) {
            return LossLink::Text {
                file: relative.to_owned(),
                line,
            };
        }
        if let Some(relative) = file.strip_prefix("quests/")
            && let Some((stem, _)) = relative.rsplit_once('.')
            && let Ok(key) = Key::new(stem)
            && project.quests.contains_key(&key)
        {
            return LossLink::Quest {
                key: key.into_string(),
                line: Some(line),
            };
        }
        if let Some(relative) = file.strip_prefix("maps/")
            && relative.ends_with(".emf")
            && let Some((stem, _)) = relative.rsplit_once('.')
            && let Ok(key) = Key::new(stem)
            && project.map_documents.contains_key(&key)
        {
            return LossLink::Map {
                key: key.into_string(),
            };
        }
    }
    LossLink::None
}

/// Builds the loss tab content from one build result and its output notes.
pub fn content_from_build(
    label: &str,
    result: &eostudio_formats::build::BuildResult,
) -> LossContent {
    let format = crate::dialogs::build::target_format_label(result.format);
    let heading = if label == "export" {
        let export_name = format.strip_suffix(" Server").unwrap_or(format);
        format!("Export to {export_name}")
    } else if label == format {
        format!("Build {format}")
    } else {
        format!("Build {label} ({format})")
    };
    let mut content = LossContent::new(result.losses.clone(), heading);
    content.output_dir = Some(result.output_dir.clone());
    for note in &result.notes {
        content.notes.push(note.clone());
    }
    for migration in &result.migrations {
        content.migrations.push(MigrationInfo {
            path: migration.path.clone(),
            schema: migration.schema.as_str().to_owned(),
            engine: migration.engine.as_str().to_owned(),
            output_dir: format!("{}/migrations", result.output_dir.trim_end_matches('/')),
        });
    }
    content
}

/// Combines several build results (Build All) into one loss tab content.
pub fn content_from_build_all(
    results: &[(String, eostudio_formats::build::BuildResult)],
) -> LossContent {
    let mut combined = LossReport::new("export", "project", "build");
    let mut notes = Vec::new();
    let mut migrations = Vec::new();
    let mut output_dir = None;
    let mut labels = Vec::new();
    for (label, result) in results {
        combined.extend(result.losses.clone());
        let format = crate::dialogs::build::target_format_label(result.format);
        if label == format {
            labels.push(format.to_owned());
        } else {
            labels.push(format!("{label} ({format})"));
        }
        for note in &result.notes {
            if !notes.contains(note) {
                notes.push(note.clone());
            }
        }
        for migration in &result.migrations {
            migrations.push(MigrationInfo {
                path: migration.path.clone(),
                schema: migration.schema.as_str().to_owned(),
                engine: migration.engine.as_str().to_owned(),
                output_dir: format!("{}/migrations", result.output_dir.trim_end_matches('/')),
            });
        }
        output_dir = Some(result.output_dir.clone());
    }
    let mut content = LossContent::new(combined, format!("Build All: {}", labels.join(", ")));
    content.notes = notes;
    content.migrations = migrations;
    content.output_dir = output_dir;
    content
}
