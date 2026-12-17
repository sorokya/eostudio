//! The "Loss report" document tab (M11 C): grouped by file/table, sortable,
//! linkable entries, migration scripts with an "Open folder" link, and an
//! "Export JSON" button.

use bevel::{
    Align, Anchors, Bevel, Button, Column, FileDialog, FileDialogOptions, FileDialogResult,
    FileFilter, FileView, Handle, Label, LinkLabel, ListItem, ListView, ListViewStyle, Panel, Ui,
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

/// One row of the loss list: a bold group heading or an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LossRowData {
    Group { label: String, count: usize },
    Entry { entry: usize },
}

/// Widgets and state of the Loss report document.
#[derive(Debug)]
pub struct LossDoc {
    pub list: Handle<ListView<Msg>>,
    #[allow(dead_code)] // kept for tests and future summary updates
    pub summary: Handle<Label>,
    #[allow(dead_code)] // kept for tests and keyboard shortcuts
    pub export_button: Handle<Button<Msg>>,
    #[allow(dead_code)] // kept for tests and layout refresh
    pub migration_links: Vec<Handle<LinkLabel<Msg>>>,
    pub content: LossContent,
    pub rows: Vec<LossRowData>,
    /// Display labels for each report issue's Record column.
    pub record_labels: Vec<String>,
    pub sort_column: usize,
    pub sort_ascending: bool,
    pub exported_json: Option<String>,
}

const LOSS_COLUMNS: [(&str, i32); 6] = [
    ("Severity", 90),
    ("Action", 96),
    ("Code", 130),
    ("Record", 200),
    ("Field", 90),
    ("Detail", 225),
];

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

fn sort_entries(
    report: &LossReport,
    groups: &mut [(String, Vec<usize>)],
    column: usize,
    ascending: bool,
) {
    for (_, indices) in groups.iter_mut() {
        indices.sort_by(|left, right| {
            let left_entry = &report.issues[*left];
            let right_entry = &report.issues[*right];
            let order = match column {
                0 => severity_rank(left_entry.severity).cmp(&severity_rank(right_entry.severity)),
                1 => left_entry.action.as_str().cmp(right_entry.action.as_str()),
                2 => left_entry.code.cmp(&right_entry.code),
                3 => left_entry.record.cmp(&right_entry.record),
                4 => left_entry.field.cmp(&right_entry.field),
                _ => left_entry.detail.cmp(&right_entry.detail),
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
            self.sort_column,
            self.sort_ascending,
        );
        let mut rows = Vec::new();
        for (label, entries) in groups {
            rows.push(LossRowData::Group {
                label,
                count: entries.len(),
            });
            for entry in entries {
                rows.push(LossRowData::Entry { entry });
            }
        }
        self.rows = rows;
    }

    fn item_for(&self, row: &LossRowData) -> ListItem {
        match row {
            LossRowData::Group { label, count } => {
                let mut item = ListItem::new(format!("{label} ({count})"))
                    .hint(format!("{label}: {count} loss entries"));
                for _ in 1..LOSS_COLUMNS.len() {
                    item = item.subitem(String::new());
                }
                item
            }
            LossRowData::Entry { entry } => {
                let Some(issue) = self.content.report.issues.get(*entry) else {
                    return ListItem::new("");
                };
                let record_label = self
                    .record_labels
                    .get(*entry)
                    .cloned()
                    .unwrap_or_else(|| issue.record.clone());
                let record = match issue.line {
                    Some(line) if !issue.record.is_empty() => {
                        format!("{record_label} (line {line})")
                    }
                    Some(line) => format!("line {line}"),
                    None => record_label,
                };
                ListItem::new(severity_label(issue.severity))
                    .subitem(issue.action.as_str())
                    .subitem(issue.code.clone())
                    .subitem(record)
                    .subitem(issue.field.clone())
                    .subitem(issue.detail.clone())
                    .hint(format!(
                        "{}{}{}\n{}{}",
                        group_key(issue),
                        if issue.table.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", issue.table)
                        },
                        if issue.record.is_empty() {
                            String::new()
                        } else {
                            format!(" / {}", issue.record)
                        },
                        issue.detail,
                        if issue.old.is_empty() && issue.new.is_empty() {
                            String::new()
                        } else {
                            format!("\n{} -> {}", issue.old, issue.new)
                        }
                    ))
            }
        }
    }

    fn refresh_list(&mut self, ui: &mut Ui<Msg>) {
        self.rebuild_rows();
        let items: Vec<ListItem> = self.rows.iter().map(|row| self.item_for(row)).collect();
        ui[self.list].set_items(items);
        ui[self.list].set_sort_indicator(Some((self.sort_column, self.sort_ascending)));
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
        return issue.record.clone();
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
        return issue.record.clone();
    };
    if table.is_empty() {
        return issue.record.clone();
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
        return issue.record.clone();
    }
    let name = crate::tooltips::display_name(project, &table, &key);
    if name == key.as_str() {
        key.to_string()
    } else {
        format!("{name} ({key})")
    }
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
            .bounds(10, 6, 660, 32),
    );
    let export_button = ui.add(
        header,
        Button::new("Export &JSON\u{2026}")
            .bounds(700, 8, 146, 23)
            .anchors(Anchors::RIGHT | Anchors::TOP)
            .on_click(Msg::Work(WorkMsg::LossExportJson)),
    );
    let mut y = 40;
    if !notes.is_empty() {
        let notes_text = notes.join("\n");
        ui.add(
            header,
            Label::new(notes_text)
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(10, y, 840, notes_height)
                .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
        );
        y += notes_height;
    }
    let mut migration_links = Vec::new();
    if !migrations.is_empty() {
        ui.add(
            header,
            Label::new("Migration scripts:")
                .show_accel_char(false)
                .bold(true)
                .bounds(10, y, 300, 14),
        );
        y += 16;
        for migration in &migrations {
            let label = format!(
                "{} ({}, {})",
                migration.path, migration.schema, migration.engine
            );
            ui.add(
                header,
                Label::new(label.clone())
                    .show_accel_char(false)
                    .bounds(18, y, 640, 16)
                    .hint(label)
                    .anchors(Anchors::LEFT | Anchors::RIGHT | Anchors::TOP),
            );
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
            y += 20;
        }
    }
    let mut list_view = ListView::new()
        .style(ListViewStyle::Report)
        .row_select(true)
        .show_header(true)
        .align(Align::Client)
        .bounds(0, 0, 0, 0)
        .on_activate(|row| Msg::Work(WorkMsg::LossActivate(row)))
        .on_column_click(|column| Msg::Work(WorkMsg::LossSort(column)));
    for (caption, width) in LOSS_COLUMNS {
        list_view = list_view.column(Column::new(caption).width(width));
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
        content,
        rows: Vec::new(),
        record_labels,
        sort_column: 0,
        sort_ascending: true,
        exported_json: None,
    };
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
                    loss.sort_column = column.min(LOSS_COLUMNS.len() - 1);
                    loss.sort_ascending = true;
                }
                loss.refresh_list(ui);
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
                        self.open_map_at(ui, &key, None);
                    } else {
                        self.open_document(DocKey::Record { table, key }, ui);
                    }
                }
            }
            LossLink::Map { key } => {
                if let Ok(key) = Key::new(key) {
                    self.open_map_at(ui, &key, None);
                }
            }
            LossLink::Quest { key, line } => {
                if let Ok(key) = Key::new(key) {
                    self.open_quest_at(ui, &key, line, None);
                }
            }
            LossLink::Text { file, line } => {
                self.open_text_at(ui, &file, line);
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
    let heading = if label == "export" {
        format!("Export ({})", result.format)
    } else {
        format!("Build {label} ({})", result.format)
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
        labels.push(format!("{label} ({})", result.format));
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
