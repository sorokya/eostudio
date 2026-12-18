//! The "Loss report" document tab (M11 C): grouped by file/table, sortable,
//! linkable entries, migration scripts with an "Open folder" link, and an
//! "Export JSON" button.

use bevel::{
    Align, Anchors, Bevel, Button, Canvas, Column, FileDialog, FileDialogOptions, FileDialogResult,
    FileFilter, FileView, Handle, Label, LinkLabel, ListGroup, ListItem, ListView, ListViewStyle,
    Panel, Ui,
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
    Action,
    Code,
    Record,
    Field,
    Detail,
}

impl LossColumn {
    fn caption(self) -> &'static str {
        match self {
            Self::Severity => "Severity",
            Self::Action => "Action",
            Self::Code => "Code",
            Self::Record => "Record",
            Self::Field => "Field",
            Self::Detail => "Detail",
        }
    }

    fn width(self, with_severity: bool) -> i32 {
        match self {
            Self::Severity => 72,
            Self::Action => {
                if with_severity {
                    108
                } else {
                    112
                }
            }
            Self::Code => {
                if with_severity {
                    132
                } else {
                    148
                }
            }
            Self::Record => {
                if with_severity {
                    200
                } else {
                    222
                }
            }
            Self::Field => {
                if with_severity {
                    92
                } else {
                    100
                }
            }
            Self::Detail => {
                if with_severity {
                    220
                } else {
                    258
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
    pub sort_column: usize,
    pub sort_ascending: bool,
    pub exported_json: Option<String>,
}

fn group_key(entry: &LossEntry) -> String {
    if !entry.file.trim().is_empty() {
        return entry.file.clone();
    }
    if !entry.table.trim().is_empty() {
        return entry.table.clone();
    }
    "(no file or table)".to_owned()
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
    columns.extend([
        LossColumn::Action,
        LossColumn::Code,
        LossColumn::Record,
        LossColumn::Field,
        LossColumn::Detail,
    ]);
    columns
}

fn sort_entries(
    report: &LossReport,
    groups: &mut [(String, Vec<usize>)],
    columns: &[LossColumn],
    column_index: usize,
    ascending: bool,
) {
    let column = columns
        .get(column_index)
        .copied()
        .unwrap_or(LossColumn::Action);
    for (_, indices) in groups.iter_mut() {
        indices.sort_by(|left, right| {
            let left_entry = &report.issues[*left];
            let right_entry = &report.issues[*right];
            let order = match column {
                LossColumn::Severity => {
                    severity_rank(left_entry.severity).cmp(&severity_rank(right_entry.severity))
                }
                LossColumn::Action => left_entry.action.as_str().cmp(right_entry.action.as_str()),
                LossColumn::Code => left_entry.code.cmp(&right_entry.code),
                LossColumn::Record => left_entry.record.cmp(&right_entry.record),
                LossColumn::Field => left_entry.field.cmp(&right_entry.field),
                LossColumn::Detail => left_entry.detail.cmp(&right_entry.detail),
            };
            let order = order.then_with(|| left.cmp(right));
            if ascending { order } else { order.reverse() }
        });
    }
}

impl LossDoc {
    fn group_entries(&self) -> Vec<(String, Vec<usize>)> {
        let mut map: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, entry) in self.content.report.issues.iter().enumerate() {
            map.entry(group_key(entry)).or_default().push(index);
        }
        map.into_iter().collect()
    }

    pub(crate) fn rebuild_rows(&mut self) {
        let mut groups = self.group_entries();
        sort_entries(
            &self.content.report,
            &mut groups,
            &self.columns,
            self.sort_column,
            self.sort_ascending,
        );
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
            .unwrap_or_else(|| issue.record.clone());
        match issue.line {
            Some(line) if !issue.record.is_empty() => format!("{record_label} (line {line})"),
            Some(line) => format!("line {line}"),
            None => record_label,
        }
    }

    fn cell_text(&self, entry: usize, issue: &LossEntry, column: LossColumn) -> String {
        match column {
            LossColumn::Severity => severity_label(issue.severity).to_owned(),
            LossColumn::Action => issue.action.as_str().to_owned(),
            LossColumn::Code => issue.code.clone(),
            LossColumn::Record => self.record_cell(entry, issue),
            LossColumn::Field => issue.field.clone(),
            LossColumn::Detail => issue.detail.clone(),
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
    pub fn detail_text(&self, entry: usize) -> String {
        let Some(issue) = self.content.report.issues.get(entry) else {
            return String::new();
        };
        let mut text = String::new();
        text.push_str(&format!(
            "File: {}",
            if issue.file.is_empty() {
                "(none)"
            } else {
                &issue.file
            }
        ));
        if !issue.table.is_empty() {
            text.push_str(&format!("   Table: {}", issue.table));
        }
        if !issue.record.is_empty() {
            text.push_str(&format!(
                "   Record: {}",
                self.record_labels
                    .get(entry)
                    .map(String::as_str)
                    .unwrap_or(&issue.record)
            ));
        }
        text.push('\n');
        if !issue.field.is_empty() {
            text.push_str(&format!("Field: {}   ", issue.field));
        }
        text.push_str(&format!(
            "{} ({})   Severity: {}\n",
            issue.action.as_str(),
            issue.code,
            severity_label(issue.severity)
        ));
        text.push_str(&issue.detail);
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
        ui[self.detail_label].set_bounds(10, 6, (width - 20).max(100), 78);
        let mut fixed = 0;
        for (index, column) in self.columns.iter().enumerate() {
            let w = match column {
                LossColumn::Severity => 72,
                LossColumn::Action => 112,
                LossColumn::Code => 142,
                LossColumn::Record => 200,
                LossColumn::Field => 92,
                LossColumn::Detail => 0,
            };
            if *column != LossColumn::Detail {
                fixed += w;
                ui[self.list].set_column_width(index, w);
            }
        }
        if let Some(index) = self
            .columns
            .iter()
            .position(|column| *column == LossColumn::Detail)
        {
            // Reserve border and vertical scrollbar room so a long report does
            // not show a horizontal scrollbar.
            let detail_w = (width - 22 - fixed).max(150);
            ui[self.list].set_column_width(index, detail_w);
        }
    }
}

/// Formats a loss entry's Record column as the project record's display name with its key
/// (for attached tables such as drops, the owner record's name and key).
fn loss_record_label(project: Option<&Project>, issue: &LossEntry) -> String {
    let raw = issue.record.trim();
    if raw.is_empty() {
        return issue.record.clone();
    }
    let Some(project) = project else {
        return crate::display::humanize_slug(raw);
    };
    let mut key = Key::new(raw).ok();
    let mut table = issue.table.clone();
    if let Some(schema) = project.schema(&issue.table)
        && let Some(attachment) = &schema.attach_to
    {
        table = attachment.table.clone();
        if key.is_none()
            && let Ok(id) = raw.parse::<u32>()
        {
            key = project
                .lock
                .table(&table)
                .and_then(|lock| lock.key_of(id))
                .cloned();
        }
    }
    let Some(key) = key else {
        return crate::display::humanize_slug(raw);
    };
    if table.is_empty() {
        return crate::display::humanize_slug(raw);
    }
    let exists = if table == "maps" || table == "quests" {
        table == "maps" && project.map_documents.contains_key(&key)
            || table == "quests" && project.quests.contains_key(&key)
    } else {
        project
            .tables
            .get(&table)
            .is_some_and(|records| records.contains_key(&key))
    };
    if !exists {
        return crate::display::humanize_slug(raw);
    }
    crate::display::record_name(project, &table, &key)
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
    let note_lines = notes.len() as i32;
    let notes_height = if notes.is_empty() {
        0
    } else {
        (note_lines * 16 + 8).clamp(20, 74)
    };
    let migrations_height = if migrations.is_empty() {
        0
    } else {
        16 + migrations.len() as i32 * 20
    };
    let header_height =
        44 + notes_height + migrations_height + if migrations.is_empty() { 4 } else { 10 };
    let header = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 860, header_height),
    );
    let summary_text = if report.is_empty() {
        format!("{heading} \u{2014} no losses")
    } else {
        format!(
            "{heading} \u{2014} {} issue(s): {} dropped, {} approximated, {} normalised, {} defaulted. Double-click an entry to open its record, map, quest or line.",
            report.summary.total,
            report.summary.dropped,
            report.summary.approximated,
            report.summary.normalised,
            report.summary.defaulted
        )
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
        Button::new("Export &JSON\u{2026}")
            .bounds(700, 8, 146, 23)
            .anchors(Anchors::RIGHT | Anchors::TOP)
            .on_click(Msg::Work(WorkMsg::LossExportJson)),
    );
    let mut y = 40;
    let mut header_labels = Vec::new();
    if !notes.is_empty() {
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
    let mut migration_links = Vec::new();
    let mut migration_link_ys = Vec::new();
    if !migrations.is_empty() {
        let heading = ui.add(
            header,
            Label::new("Migration scripts:")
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
                LinkLabel::new("Open folder")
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
    let detail_panel = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Bottom)
            .bounds(0, 0, 860, 92),
    );
    let detail_label = ui.add(
        detail_panel,
        Label::new("Select an entry to see its full details.")
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(10, 6, 840, 78)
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
        .row_select(true)
        .show_header(true)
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
    let record_labels = content
        .report
        .issues
        .iter()
        .map(|issue| loss_record_label(project, issue))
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
        sort_column: 0,
        sort_ascending: true,
        exported_json: None,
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
    let title = "Loss report";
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
    if let Some(list) = app
        .documents
        .iter()
        .find(|doc| doc.key == key)
        .and_then(|doc| doc.loss.as_ref())
        .map(|loss| loss.list)
    {
        ui.focus(list);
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
            .title("Export Loss Report")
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

    fn open_folder(&mut self, ui: &mut Ui<Msg>, path: &str) {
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
        format!("Export ({format})")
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
