//! Semantic diff and history documents (M10 B, DESIGN.md §6.8).
//!
//! Records render as a field table (label, before, after) with changed rows
//! highlighted; maps render as a before/after map viewer with changed tiles and
//! entities outlined; quests and client text render as a unified text diff.
//! History lists commits and double-clicking a commit opens a diff.

use std::path::Path;

use bevel::{
    Align, Bevel, Button, Canvas, Color, Column, DockPanel, Drawing, Handle, Image,
    Key as BevelKey, KeyEvent, Label, ListItem, ListView, ListViewStyle, Memo, MouseButton,
    MouseEvent, MouseKind, Panel, ScrollBars, Size, Ui, Viewport,
};
use eostudio_core::keys::Key;
use eostudio_core::map_model::MapDocument as CoreMapDocument;
use eostudio_core::project::Project;
use eostudio_core::record::toml::record_from_toml_with_owner;
use eostudio_core::record::{Record, RefValue, Value};
use eostudio_core::schema::{Field, FieldRef, Role, Schema};
use eostudio_git::{
    CommitInfo, DiffSide, EditStatus, FileChange, GitRepo, MapDiff, RecordDiff, SemanticFileDiff,
    TextDiff,
};
use eostudio_render::gpu::SceneViewport;
use eostudio_render::map::{
    MapHooks, MapRenderOptions, default_view_center, map_scene, tile_to_view,
};
use eostudio_render::{Camera, Clock, IRect, Line, Scene};

use crate::app::App;
use crate::app_colors::AppColors;
use crate::documents::{DocKey, Document, document_title};
use crate::map_doc::{
    ZOOM_DEFAULT, camera_for_center, next_zoom_in, next_zoom_out, normalize_zoom,
    pan_camera_for_drag, zoom_camera_around,
};
use crate::msg::{GitMsg, Msg};
use crate::shell::status;

const RECORD_HEADER_HEIGHT: i32 = 26;
const RECORD_ROW_HEIGHT: i32 = 24;

/// A readable display name for a repository-relative path, resolving records,
/// maps, quests and client files to their plain display names and never
/// falling back to a raw snake_case key.
pub(crate) fn path_display_name(project: Option<&Project>, path: &str) -> String {
    crate::display::repo_path_title(project, path)
}

/// The repository-relative path for a project tree node, when it maps to one file.
pub(crate) fn history_path_for_node(project: &Project, node_key: &str) -> Option<String> {
    if let Some(rest) = node_key.strip_prefix("record:") {
        let (table, key) = rest.split_once(':')?;
        return Some(format!("{table}/{key}.toml"));
    }
    if let Some(key) = node_key.strip_prefix("map:") {
        return Some(format!("maps/{key}.toml"));
    }
    if let Some(key) = node_key.strip_prefix("quest:") {
        let extension = Key::new(key)
            .ok()
            .and_then(|key| project.quests.get(&key))
            .map(|source| source.dialect.extension())
            .unwrap_or("oqf");
        return Some(format!("quests/{key}.{extension}"));
    }
    if let Some(file) = node_key
        .strip_prefix("string:")
        .or_else(|| node_key.strip_prefix("help:"))
    {
        return Some(format!("client/{file}"));
    }
    if let Some(table) = node_key.strip_prefix("schema:") {
        return Some(format!("schema/{table}.toml"));
    }
    if node_key == "formulas" {
        return Some("formulas.toml".to_owned());
    }
    if let Some(screen) = node_key.strip_prefix("gui-screen:") {
        return Some(format!("gui/screens/{screen}.toml"));
    }
    if node_key == "gui-theme" {
        return Some("gui/theme.toml".to_owned());
    }
    if node_key == "gui-messages" {
        return Some("gui/messages.toml".to_owned());
    }
    None
}

/// The repository-relative path for a record document.
pub(crate) fn record_path(table: &str, key: &Key) -> String {
    format!("{table}/{key}.toml")
}

/// Human-readable title for a record table name.
pub(crate) fn table_title(project: Option<&Project>, table: &str) -> String {
    crate::display::table_title_in(project, table)
}

fn edit_status_label(status: EditStatus) -> &'static str {
    match status {
        EditStatus::Added => "Added",
        EditStatus::Modified => "Modified",
        EditStatus::Deleted => "Deleted",
    }
}

/// Plain-language description of the two snapshots a diff compares.
fn compare_detail(from: Option<&str>, to: Option<&str>) -> String {
    let revision = |rev: &str| {
        if rev == "HEAD" {
            "the last commit".to_owned()
        } else if rev.starts_with("HEAD~") {
            "an earlier commit".to_owned()
        } else if rev.chars().all(|ch| ch.is_ascii_hexdigit()) && rev.len() >= 7 {
            format!("commit {}", rev.chars().take(7).collect::<String>())
        } else {
            rev.to_owned()
        }
    };
    match (from, to) {
        (Some(from), Some(to)) => {
            format!("Changes between {} and {}", revision(from), revision(to))
        }
        (Some(from), None) => format!("Working tree changes since {}", revision(from)),
        (None, Some(to)) => format!("Changes in {}", revision(to)),
        (None, None) => "Working tree changes".to_owned(),
    }
}

/// The state and widgets of one semantic diff or history document.
#[derive(Debug)]
pub enum GitDoc {
    Record(RecordDiffDoc),
    Map(Box<MapDiffDoc>),
    Text(TextDiffDoc),
    History(HistoryDoc),
}

/// One side of a record diff row, already formatted the way the record
/// form displays the field (schema labels, reference names, graphic thumbs).
#[derive(Debug, Clone)]
pub(crate) struct DiffCell {
    pub text: String,
    pub image: Option<Image>,
}

/// One displayed row of a record field diff.
#[derive(Debug, Clone)]
pub(crate) struct RecordDiffRow {
    #[allow(dead_code)] // inspected by tests
    pub field: String,
    pub label: String,
    pub before: Option<DiffCell>,
    pub after: Option<DiffCell>,
}

#[derive(Debug)]
pub struct RecordDiffDoc {
    pub diff: RecordDiff,
    pub(crate) display_rows: Vec<RecordDiffRow>,
    pub canvas: Handle<Canvas<Msg>>,
    pub scroll: i32,
    pub size: (i32, i32),
}

#[derive(Debug)]
#[allow(dead_code)] // fields inspected by tests
pub struct TextDiffDoc {
    pub diff: TextDiff,
    pub memo: Handle<Memo<Msg>>,
    pub unified: String,
}

#[derive(Debug)]
pub struct HistoryDoc {
    pub path: Option<String>,
    pub commits: Vec<CommitInfo>,
    pub list: Handle<ListView<Msg>>,
}

#[derive(Debug, Clone, Copy)]
struct MapDrag {
    start_pos: (i32, i32),
    start_camera: (f64, f64),
    zoom_percent: u16,
}

#[derive(Debug)]
#[allow(dead_code)] // path/key/summary inspected by tests
pub struct MapDiffDoc {
    pub path: String,
    pub key: Option<Key>,
    pub diff: MapDiff,
    pub before: Option<CoreMapDocument>,
    pub after: Option<CoreMapDocument>,
    pub show_before: bool,
    pub viewport: Handle<Viewport<Msg, SceneViewport>>,
    pub before_button: Handle<Button<Msg>>,
    pub after_button: Handle<Button<Msg>>,
    pub summary_label: Handle<Label>,
    pub camera: (f64, f64),
    pub zoom: u16,
    pub view_size: (i32, i32),
    pub scene_lines: usize,
    drag: Option<MapDrag>,
}

/// Opens a Git history or semantic diff document.
pub(crate) fn open_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    match key {
        DocKey::GitHistory { .. } => open_history_document(app, ui, key),
        DocKey::GitDiff { .. } => open_diff_document(app, ui, key),
        _ => {}
    }
}

fn repo_for_app(app: &App) -> Result<(GitRepo, std::path::PathBuf), String> {
    let Some(open) = app.open.as_ref() else {
        return Err("No project is open".to_owned());
    };
    let path = app
        .git
        .repo_root
        .clone()
        .unwrap_or_else(|| open.path.clone());
    let repo = GitRepo::discover(&path).map_err(|error| error.to_string())?;
    let root = repo.root().to_path_buf();
    Ok((repo, root))
}

fn open_history_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::GitHistory { path } = key else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let (repo, _root) = match repo_for_app(app) {
        Ok(repo) => repo,
        Err(error) => {
            status::set_message(ui, app.status, "Not a Git repository");
            app.log_output(ui, format!("Git history unavailable: {error}"));
            return;
        }
    };
    let commits = match path {
        Some(path) => repo.history_path(path, Some(200)),
        None => repo.history(Some(200)),
    };
    let commits = match commits {
        Ok(commits) => commits,
        Err(error) => {
            let message = format!("Could not read history: {error}");
            status::set_message(ui, app.status, message.clone());
            app.log_output(ui, message);
            return;
        }
    };
    let title = document_title(Some(&project), key);
    let id = key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
    let count = commits.len();
    let commits_text = format!("{count} commit{}", if count == 1 { "" } else { "s" });
    let (heading, detail) = match path {
        Some(path) => (
            path_display_name(Some(&project), path),
            format!("File history \u{00b7} {commits_text} \u{00b7} newest first"),
        ),
        None => (
            project.manifest.name.clone(),
            format!("Project history \u{00b7} {commits_text} \u{00b7} newest first"),
        ),
    };
    crate::shell::doc_header::build_default(ui, root, heading, detail);
    let doc_key = key.clone();
    let items: Vec<ListItem> = commits
        .iter()
        .map(|commit| {
            ListItem::new(commit.short_id.clone())
                .subitem(commit.summary.clone())
                .subitem(commit.author_name.clone())
                .subitem(format_commit_time(commit.time))
        })
        .collect();
    let resize_doc = doc_key.clone();
    ui.add(
        root,
        Canvas::new().align(Align::Client).on_resize(move |size| {
            Msg::Git(GitMsg::HistoryResize {
                doc: resize_doc.clone(),
                width: size.width,
            })
        }),
    );
    let list = ui.add(
        root,
        ListView::new()
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .align(Align::Client)
            .column(Column::new("Commit").with_width(84))
            .column(Column::new("Summary").with_width(380))
            .column(Column::new("Author").with_width(150))
            .column(Column::new("Date").with_width(140))
            .items(items)
            .on_activate(move |row| {
                Msg::Git(GitMsg::HistoryActivate {
                    doc: doc_key.clone(),
                    row,
                })
            }),
    );
    if !commits.is_empty() {
        ui[list].set_selected(Some(0));
    }
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.git = Some(GitDoc::History(HistoryDoc {
        path: path.clone(),
        commits,
        list,
    }));
    app.documents.push(document);
    ui.activate_panel(panel);
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

/// Re-opens a history commit as a semantic diff document for one path.
pub(crate) fn open_commit_diff(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey, row: usize) -> bool {
    let (path, commit) = {
        let Some(document) = app.documents.iter().find(|document| &document.key == doc) else {
            return false;
        };
        let Some(GitDoc::History(history)) = document.git.as_ref() else {
            return false;
        };
        let Some(commit) = history.commits.get(row) else {
            return false;
        };
        (history.path.clone(), commit.id.clone())
    };
    let Ok((repo, _root)) = repo_for_app(app) else {
        return false;
    };
    let parent_spec = format!("{commit}^");
    let has_parent = repo.gix().rev_parse_single(parent_spec.as_str()).is_ok();
    if let Some(path) = path {
        let (from, to) = if has_parent {
            (Some(format!("{commit}^")), Some(commit))
        } else {
            // A root commit has no parent snapshot; show it against the working tree.
            (Some(commit), None)
        };
        app.open_document(DocKey::GitDiff { path, from, to }, ui);
        return true;
    }
    // Repository history: open the first semantic change in the commit.
    let (from, to) = if has_parent {
        (Some(format!("{commit}^")), Some(commit))
    } else {
        (Some(commit), None)
    };
    let from_side = from
        .as_deref()
        .map(DiffSide::Revision)
        .unwrap_or(DiffSide::WorkingTree);
    let to_side = to
        .as_deref()
        .map(DiffSide::Revision)
        .unwrap_or(DiffSide::WorkingTree);
    match repo.semantic_diff(from_side, to_side) {
        Ok(diff) => {
            if let Some(first) = diff.files.first() {
                let path = first.path.clone();
                app.open_document(DocKey::GitDiff { path, from, to }, ui);
                return true;
            }
            status::set_message(ui, app.status, "This commit has no semantic changes");
        }
        Err(error) => {
            let message = format!("Could not compute commit diff: {error}");
            status::set_message(ui, app.status, message.clone());
            app.log_output(ui, message);
        }
    }
    false
}

fn open_diff_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::GitDiff { path, from, to } = key else {
        return;
    };
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(source) = app.bitmaps.clone() else {
        return;
    };
    let (repo, repo_root) = match repo_for_app(app) {
        Ok(repo) => repo,
        Err(error) => {
            status::set_message(ui, app.status, "Not a Git repository");
            app.log_output(ui, format!("Semantic diff unavailable: {error}"));
            return;
        }
    };
    let from_side = from
        .as_deref()
        .map(DiffSide::Revision)
        .unwrap_or(DiffSide::WorkingTree);
    let to_side = to
        .as_deref()
        .map(DiffSide::Revision)
        .unwrap_or(DiffSide::WorkingTree);
    let semantic = match repo.semantic_diff(from_side, to_side) {
        Ok(diff) => diff,
        Err(error) => {
            let message = format!("Could not compute semantic diff: {error}");
            status::set_message(ui, app.status, message.clone());
            app.log_output(ui, message);
            return;
        }
    };
    let Some(file) = semantic.file(path).cloned() else {
        let message = format!(
            "No semantic changes in {}",
            path_display_name(Some(&project), path)
        );
        status::set_message(ui, app.status, message.clone());
        app.log_output(ui, message);
        return;
    };
    let title = document_title(Some(&project), key);
    let id = key.panel_id();
    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), content);
    let doc_key = key.clone();
    let state = match &file.change {
        FileChange::Record(record) => build_record_diff(
            ui,
            root,
            &project,
            &source,
            &repo,
            &repo_root,
            path,
            &doc_key,
            record,
            from.as_deref(),
            to.as_deref(),
        ),
        FileChange::Map(map_diff) => build_map_diff(
            ui,
            root,
            &project,
            &source,
            &repo,
            &repo_root,
            &doc_key,
            path,
            map_diff,
            from.as_deref(),
            to.as_deref(),
        ),
        FileChange::Text(text_diff) => build_text_diff(
            ui,
            root,
            &doc_key,
            &file,
            text_diff,
            from.as_deref(),
            to.as_deref(),
        ),
    };
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.git = Some(state);
    app.documents.push(document);
    ui.activate_panel(panel);
    app.focus_document(ui, key);
    app.refresh_window_menu(ui);
    app.refresh_commands(ui);
    app.sync_caption(ui);
    let message = format!("Opened {title}");
    app.log_output(ui, message.clone());
    status::set_message(ui, app.status, message);
}

#[allow(clippy::too_many_arguments)]
fn build_record_diff(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    repo: &GitRepo,
    repo_root: &Path,
    path: &str,
    doc_key: &DocKey,
    diff: &RecordDiff,
    from: Option<&str>,
    to: Option<&str>,
) -> GitDoc {
    let table_label = table_title(Some(project), &diff.table);
    let detail = format!(
        "{} \u{00b7} {} \u{00b7} {} field{} changed \u{00b7} {}",
        table_label,
        edit_status_label(diff.status),
        diff.fields.len(),
        if diff.fields.len() == 1 { "" } else { "s" },
        compare_detail(from, to)
    );
    crate::shell::doc_header::build_default(ui, root, diff.name.clone(), detail);
    let window_color = ui.scheme().window;
    let doc_for_mouse = doc_key.clone();
    let canvas = ui.add(
        root,
        Canvas::new()
            .with_accessible_name("Record diff")
            .align(Align::Client)
            .focusable(true)
            .color(window_color)
            .on_mouse(move |event| match event.kind {
                MouseKind::Wheel(delta) if delta != 0 => Some(Msg::Git(GitMsg::DiffScroll {
                    doc: doc_for_mouse.clone(),
                    delta,
                })),
                MouseKind::WheelPixels { y, .. } if y != 0.0 => {
                    Some(Msg::Git(GitMsg::DiffScroll {
                        doc: doc_for_mouse.clone(),
                        delta: if y > 0.0 { 1 } else { -1 },
                    }))
                }
                _ => None,
            })
            .on_resize({
                let doc = doc_key.clone();
                move |size| {
                    Msg::Git(GitMsg::DiffResize {
                        doc: doc.clone(),
                        size,
                    })
                }
            }),
    );
    let display_rows =
        build_record_diff_rows(project, source, repo, repo_root, path, diff, from, to);
    let state = RecordDiffDoc {
        diff: diff.clone(),
        display_rows,
        canvas,
        scroll: 0,
        size: (840, 260),
    };
    redraw_record_diff(ui, &state);
    GitDoc::Record(state)
}

fn redraw_record_diff(ui: &mut Ui<Msg>, state: &RecordDiffDoc) {
    let scheme = ui.scheme().clone();
    let colors = AppColors::from_scheme(&scheme);
    ui[state.canvas].set_color(Some(scheme.window));
    let draw = RecordDraw {
        rows: state.display_rows.clone(),
        scroll: state.scroll,
        size: state.size,
        window: scheme.window,
        text: scheme.window_text,
        gray: scheme.gray_text,
        header: scheme.button_face,
        changed: colors.diff_changed,
        before_color: colors.diff_before,
        after_color: colors.diff_after,
        line: colors.diff_line,
    };
    ui[state.canvas].draw(move |d| draw.paint(d));
}

/// Redraws an open semantic diff after a theme or color scheme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, git: &GitDoc) {
    if let GitDoc::Record(state) = git {
        redraw_record_diff(ui, state);
    }
}

struct RecordDraw {
    rows: Vec<RecordDiffRow>,
    scroll: i32,
    size: (i32, i32),
    window: Color,
    text: Color,
    gray: Color,
    header: Color,
    changed: Color,
    before_color: Color,
    after_color: Color,
    line: Color,
}

impl RecordDraw {
    fn paint(&self, d: &mut Drawing) {
        let width = self.size.0.max(1);
        let height = self.size.1.max(1);
        d.fill_rect(bevel::Rect::new(0, 0, width, height), self.window);
        let label_w = ((width * 30) / 100).clamp(150, 280);
        let value_w = ((width - label_w) / 2).max(80);
        let before_x = label_w;
        let after_x = label_w + value_w;
        let after_w = width - after_x;
        d.fill_rect(
            bevel::Rect::new(0, 0, width, RECORD_HEADER_HEIGHT),
            self.header,
        );
        d.line(
            bevel::Point::new(0, RECORD_HEADER_HEIGHT - 1),
            bevel::Point::new(width, RECORD_HEADER_HEIGHT - 1),
            self.gray,
        );
        let columns = [
            ("Field", 0, label_w),
            ("Before", before_x, value_w),
            ("After", after_x, after_w),
        ];
        for (caption, x, w) in columns {
            if w <= 0 {
                continue;
            }
            d.push_clip(bevel::Rect::new(x, 0, w, RECORD_HEADER_HEIGHT));
            d.bold_text(bevel::Point::new(x + 8, 6), caption, self.text);
            d.pop_clip();
            if x > 0 {
                d.line(
                    bevel::Point::new(x, 0),
                    bevel::Point::new(x, height),
                    self.gray,
                );
            }
        }
        let rows_rect = bevel::Rect::new(
            0,
            RECORD_HEADER_HEIGHT,
            width,
            (height - RECORD_HEADER_HEIGHT).max(0),
        );
        d.push_clip(rows_rect);
        if self.rows.is_empty() {
            d.text(
                bevel::Point::new(10, RECORD_HEADER_HEIGHT + 10),
                "No field changes.",
                self.gray,
            );
        }
        for (index, row) in self.rows.iter().enumerate() {
            let y = RECORD_HEADER_HEIGHT + index as i32 * RECORD_ROW_HEIGHT - self.scroll;
            if y + RECORD_ROW_HEIGHT < RECORD_HEADER_HEIGHT || y > height {
                continue;
            }
            let row_rect = bevel::Rect::new(0, y, width, RECORD_ROW_HEIGHT);
            d.fill_rect(row_rect, self.changed);
            d.line(
                bevel::Point::new(0, y + RECORD_ROW_HEIGHT - 1),
                bevel::Point::new(width, y + RECORD_ROW_HEIGHT - 1),
                self.line,
            );
            d.push_clip(bevel::Rect::new(0, y, label_w, RECORD_ROW_HEIGHT));
            d.bold_text(bevel::Point::new(8, y + 5), row.label.clone(), self.text);
            d.pop_clip();
            self.paint_cell(
                d,
                before_x,
                y,
                value_w,
                row.before.as_ref(),
                "(not present)",
                self.before_color,
            );
            self.paint_cell(
                d,
                after_x,
                y,
                after_w,
                row.after.as_ref(),
                "(removed)",
                self.after_color,
            );
        }
        d.pop_clip();
        let _ = self.window;
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_cell(
        &self,
        d: &mut Drawing,
        x: i32,
        y: i32,
        width: i32,
        cell: Option<&DiffCell>,
        missing: &str,
        color: Color,
    ) {
        if width <= 0 {
            return;
        }
        d.push_clip(bevel::Rect::new(x, y, width, RECORD_ROW_HEIGHT));
        let Some(cell) = cell else {
            d.text(bevel::Point::new(x + 8, y + 5), missing.to_owned(), color);
            d.pop_clip();
            return;
        };
        let mut text_x = x + 8;
        if let Some(image) = cell.image.as_ref() {
            let max_h = RECORD_ROW_HEIGHT - 4;
            let max_w = max_h + 4;
            let (w, h) = (image.width() as i32, image.height() as i32);
            if w > 0 && h > 0 {
                let scale = (f64::from(max_w) / f64::from(w)).min(f64::from(max_h) / f64::from(h));
                let dw = ((f64::from(w) * scale).round() as i32).max(1);
                let dh = ((f64::from(h) * scale).round() as i32).max(1);
                let dest = bevel::Rect::new(x + 8, y + (RECORD_ROW_HEIGHT - dh) / 2, dw, dh);
                d.image_stretched(dest, image);
                text_x += dw + 4;
            }
        }
        d.text(bevel::Point::new(text_x, y + 5), cell.text.clone(), color);
        d.pop_clip();
    }
}

fn read_record_side(
    repo: &GitRepo,
    repo_root: &Path,
    path: &str,
    schema: &Schema,
    owner_key: &Key,
    attached: &[&Schema],
    revision: Option<&str>,
) -> Option<Record> {
    let bytes = match revision {
        Some(revision) => repo.bytes_at(revision, path).ok().flatten()?,
        None => eostudio_git::safety::read_worktree_file(repo_root, path).ok()??,
    };
    let text = std::str::from_utf8(&bytes).ok()?;
    let (record, _attached) =
        record_from_toml_with_owner(schema, owner_key, text, attached).ok()?;
    Some(record)
}

#[allow(clippy::too_many_arguments)]
fn build_record_diff_rows(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    repo: &GitRepo,
    repo_root: &Path,
    path: &str,
    diff: &RecordDiff,
    from: Option<&str>,
    to: Option<&str>,
) -> Vec<RecordDiffRow> {
    let schema = project.schema(&diff.table);
    let attached = project.attached_schemas(&diff.table);
    let owner_key = Key::new(diff.key.clone()).ok();
    let before_record = schema.zip(owner_key.as_ref()).and_then(|(schema, key)| {
        read_record_side(repo, repo_root, path, schema, key, &attached, from)
    });
    let after_record = schema.zip(owner_key.as_ref()).and_then(|(schema, key)| {
        read_record_side(repo, repo_root, path, schema, key, &attached, to)
    });
    diff.fields
        .iter()
        .map(|change| {
            let field = schema.and_then(|schema| {
                schema
                    .fields
                    .iter()
                    .find(|field| field.name == change.field)
            });
            RecordDiffRow {
                field: change.field.clone(),
                label: change.label.clone(),
                before: diff_side(
                    project,
                    source,
                    schema,
                    field,
                    before_record.as_ref(),
                    change.before.as_deref(),
                    &change.label,
                ),
                after: diff_side(
                    project,
                    source,
                    schema,
                    field,
                    after_record.as_ref(),
                    change.after.as_deref(),
                    &change.label,
                ),
            }
        })
        .collect()
}

fn read_record_bytes(
    bytes: Option<&[u8]>,
    schema: &Schema,
    owner_key: &Key,
    attached: &[&Schema],
) -> Option<Record> {
    let text = std::str::from_utf8(bytes?).ok()?;
    let (record, _attached) =
        record_from_toml_with_owner(schema, owner_key, text, attached).ok()?;
    Some(record)
}

/// Builds the same display rows as the Git record diff view for two explicit
/// byte snapshots (`mine` is the left/before side, `disk` the right/after side).
pub(crate) fn record_diff_rows_for_bytes(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    diff: &RecordDiff,
    mine: Option<&[u8]>,
    disk: Option<&[u8]>,
) -> Vec<RecordDiffRow> {
    let schema = project.schema(&diff.table);
    let attached = project.attached_schemas(&diff.table);
    let owner_key = Key::new(diff.key.clone()).ok();
    let before_record = schema
        .zip(owner_key.as_ref())
        .and_then(|(schema, key)| read_record_bytes(mine, schema, key, &attached));
    let after_record = schema
        .zip(owner_key.as_ref())
        .and_then(|(schema, key)| read_record_bytes(disk, schema, key, &attached));
    diff.fields
        .iter()
        .map(|change| {
            let field = schema.and_then(|schema| {
                schema
                    .fields
                    .iter()
                    .find(|field| field.name == change.field)
            });
            RecordDiffRow {
                field: change.field.clone(),
                label: change.label.clone(),
                before: diff_side(
                    project,
                    source,
                    schema,
                    field,
                    before_record.as_ref(),
                    change.before.as_deref(),
                    &change.label,
                ),
                after: diff_side(
                    project,
                    source,
                    schema,
                    field,
                    after_record.as_ref(),
                    change.after.as_deref(),
                    &change.label,
                ),
            }
        })
        .collect()
}

fn diff_side(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    schema: Option<&Schema>,
    field: Option<&Field>,
    record: Option<&Record>,
    raw: Option<&str>,
    fallback_label: &str,
) -> Option<DiffCell> {
    let value = record.and_then(|record| record.get(&field?.name));
    match (schema, field, record, value) {
        (Some(schema), Some(field), Some(record), Some(value)) => Some(format_diff_value(
            project,
            source,
            schema,
            field,
            record,
            value,
            raw,
            fallback_label,
        )),
        _ => raw.map(|text| DiffCell {
            text: text.to_owned(),
            image: None,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn format_diff_value(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    schema: &Schema,
    field: &Field,
    record: &Record,
    value: &Value,
    raw: Option<&str>,
    fallback_label: &str,
) -> DiffCell {
    let presentation = field.presentation_for(record);
    if matches!(value, Value::Ref(_))
        || field.reference.is_some()
        || presentation.reference.is_some()
    {
        let target =
            eostudio_core::edit::field_reference_table(field, &schema.fields, schema, record)
                .or_else(|| match presentation.reference.as_ref() {
                    Some(FieldRef::Table(table)) => Some(table.clone()),
                    _ => None,
                });
        let quest_behavior =
            eostudio_core::quest::is_quest_behavior(field.roles_for(record), target.as_deref());
        let (text, _error, resolved) = crate::editor::record::format_ref_value(
            project,
            target.as_deref(),
            value,
            quest_behavior,
        );
        let text = match value {
            Value::Ref(RefValue::Key(key)) if resolved && text != key.as_str() => {
                format!("{text} ({key})")
            }
            _ => text,
        };
        return DiffCell { text, image: None };
    }
    if let Some(file) = presentation.roles.iter().find_map(|role| match role {
        Role::Graphic(Some(file)) => Some(file.as_str()),
        _ => None,
    }) && let Value::Int(number) = value
    {
        let image = crate::editor::record::graphic_field_thumbnail(source, file, *number);
        let text = if image.is_some() {
            number.to_string()
        } else {
            format!("{fallback_label} {number}")
        };
        return DiffCell { text, image };
    }
    if presentation.widget.as_deref() == Some("choice")
        && !presentation.labels.is_empty()
        && let Value::Int(number) = value
        && let Ok(index) = usize::try_from(*number)
        && let Some(label) = presentation.labels.get(index)
    {
        return DiffCell {
            text: label.clone(),
            image: None,
        };
    }
    if presentation.widget.as_deref() == Some("checkbox") {
        let checked = match value {
            Value::Int(number) => *number != 0,
            Value::Bool(flag) => *flag,
            _ => false,
        };
        return DiffCell {
            text: checked.to_string(),
            image: None,
        };
    }
    if matches!(value, Value::List(_) | Value::Struct(_))
        && let Some(raw) = raw
    {
        return DiffCell {
            text: raw.to_owned(),
            image: None,
        };
    }
    let text = crate::editor::record::format_grid_value(
        project,
        &field.ty,
        false,
        None,
        Some(value),
        Some(schema),
        false,
    );
    DiffCell {
        text: crate::editor::record::format_value_with_unit(
            fallback_label,
            text,
            presentation.unit.as_deref(),
        ),
        image: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_text_diff(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    doc_key: &DocKey,
    file: &SemanticFileDiff,
    diff: &TextDiff,
    from: Option<&str>,
    to: Option<&str>,
) -> GitDoc {
    let heading = path_display_name(None, &file.path);
    let detail = format!(
        "{} \u{00b7} {} hunk{} changed \u{00b7} {}",
        edit_status_label(diff.status),
        diff.hunks.len(),
        if diff.hunks.len() == 1 { "" } else { "s" },
        compare_detail(from, to)
    );
    let _ = doc_key;
    crate::shell::doc_header::build_default(ui, root, heading, detail);
    let unified = unified_text(diff);
    let memo = ui.add(
        root,
        Memo::new(unified.clone())
            .read_only(true)
            .word_wrap(false)
            .with_scroll_bars(ScrollBars::Both)
            .align(Align::Client),
    );
    let _ = file.name;
    GitDoc::Text(TextDiffDoc {
        diff: diff.clone(),
        memo,
        unified,
    })
}

fn unified_text(diff: &TextDiff) -> String {
    let mut out = String::new();
    if diff.hunks.is_empty() {
        return "(no textual changes)\n".to_owned();
    }
    for hunk in &diff.hunks {
        out.push_str(&format!(
            "@@ -{},{} +{},{} @@\n",
            hunk.old_start, hunk.old_length, hunk.new_start, hunk.new_length
        ));
        for line in &hunk.lines {
            let (prefix, old, new) = match line.kind {
                eostudio_git::TextLineKind::Context => (" ", line.old_line, line.new_line),
                eostudio_git::TextLineKind::Added => ("+", None, line.new_line),
                eostudio_git::TextLineKind::Removed => ("-", line.old_line, None),
            };
            let old_text = old
                .map(|number| format!("{number:>4}"))
                .unwrap_or_else(|| "    ".to_owned());
            let new_text = new
                .map(|number| format!("{number:>4}"))
                .unwrap_or_else(|| "    ".to_owned());
            out.push_str(&format!("{old_text} {new_text} {prefix}{}\n", line.text));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_map_diff(
    ui: &mut Ui<Msg>,
    root: Handle<Panel>,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    repo: &GitRepo,
    repo_root: &Path,
    doc_key: &DocKey,
    path: &str,
    diff: &MapDiff,
    from: Option<&str>,
    to: Option<&str>,
) -> GitDoc {
    let schema = project.map_schema().cloned();
    let before = schema
        .as_ref()
        .and_then(|schema| read_map_side(repo, repo_root, path, schema, from));
    let after = schema
        .as_ref()
        .and_then(|schema| read_map_side(repo, repo_root, path, schema, to));
    let mapping = eostudio_git::map_path(path);

    let summary = format!(
        "{} \u{00b7} {} tile{} \u{00b7} {} entit{} changed \u{00b7} {}",
        edit_status_label(diff.status),
        diff.tiles.len(),
        if diff.tiles.len() == 1 { "" } else { "s" },
        diff.entities.len(),
        if diff.entities.len() == 1 { "y" } else { "ies" },
        compare_detail(from, to)
    );
    let header = crate::shell::doc_header::build_default(ui, root, diff.name.clone(), summary);
    let summary_label = header.detail;
    let toolbar = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::Lowered)
            .align(Align::Top)
            .bounds(0, 0, 0, 32),
    );
    let before_button = ui.add(
        toolbar,
        Button::new("Before")
            .toggle(true)
            .checked(false)
            .with_hint("Show the old map version")
            .bounds(6, 5, 68, 22)
            .on_toggle({
                let doc = doc_key.clone();
                move |_| {
                    Msg::Git(GitMsg::DiffMapSide {
                        doc: doc.clone(),
                        before: true,
                    })
                }
            }),
    );
    let after_button = ui.add(
        toolbar,
        Button::new("After")
            .toggle(true)
            .checked(true)
            .with_hint("Show the new map version")
            .bounds(78, 5, 68, 22)
            .on_toggle({
                let doc = doc_key.clone();
                move |_| {
                    Msg::Git(GitMsg::DiffMapSide {
                        doc: doc.clone(),
                        before: false,
                    })
                }
            }),
    );

    let viewport = ui.add(
        root,
        Viewport::new(SceneViewport::new(source.clone()))
            .with_accessible_name("Map diff view")
            .with_accessible_description(
                "Map diff view: right-drag to pan and use the wheel to zoom",
            )
            .align(Align::Client)
            .focusable(true)
            .animate(false)
            .on_mouse({
                let doc = doc_key.clone();
                move |event| {
                    Some(Msg::Git(GitMsg::DiffMapMouse {
                        doc: doc.clone(),
                        event,
                    }))
                }
            })
            .on_key({
                let doc = doc_key.clone();
                move |event| {
                    let handled =
                        matches!(event.key, BevelKey::Char('+' | '=' | '-' | '0' | 'b' | 'B'));
                    handled.then(|| {
                        Msg::Git(GitMsg::DiffMapKey {
                            doc: doc.clone(),
                            event: event.clone(),
                        })
                    })
                }
            })
            .on_resize({
                let doc = doc_key.clone();
                move |size| {
                    Msg::Git(GitMsg::DiffMapResize {
                        doc: doc.clone(),
                        size,
                    })
                }
            }),
    );

    let view_size = (620, 300);
    let zoom = ZOOM_DEFAULT;
    let center = schema
        .as_ref()
        .zip(after.as_ref().or(before.as_ref()))
        .map(|(schema, map)| default_view_center(schema, map))
        .unwrap_or((0, 0));
    let camera = camera_for_center(view_size, center, zoom);
    let mut state = MapDiffDoc {
        path: path.to_owned(),
        key: mapping.record_key(),
        diff: diff.clone(),
        before,
        after,
        show_before: false,
        viewport,
        before_button,
        after_button,
        summary_label,
        camera,
        zoom,
        view_size,
        scene_lines: 0,
        drag: None,
    };
    rebuild_map_diff(ui, doc_key, &mut state, project, source);
    GitDoc::Map(Box::new(state))
}

fn read_map_side(
    repo: &GitRepo,
    root: &Path,
    path: &str,
    schema: &Schema,
    revision: Option<&str>,
) -> Option<CoreMapDocument> {
    let bytes = match revision {
        Some(revision) => repo.bytes_at(revision, path).ok().flatten()?,
        None => eostudio_git::safety::read_worktree_file(root, path).ok()??,
    };
    let text = String::from_utf8_lossy(&bytes);
    CoreMapDocument::from_toml(schema, &text).ok()
}

struct EmptyMapHooks;

impl MapHooks for EmptyMapHooks {}

fn rebuild_map_diff(
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    state: &mut MapDiffDoc,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
) {
    let schema = project.map_schema();
    let map = if state.show_before {
        state.before.as_ref()
    } else {
        state.after.as_ref()
    };
    let zoom = state.zoom.max(1);
    let zoom64 = i64::from(zoom);
    let view_w = ((i64::from(state.view_size.0.max(1)) * 100 + zoom64 - 1) / zoom64) as i32;
    let view_h = ((i64::from(state.view_size.1.max(1)) * 100 + zoom64 - 1) / zoom64) as i32;
    let view = IRect::new(
        state.camera.0.floor() as i32 - 2,
        state.camera.1.floor() as i32 - 2,
        view_w + 4,
        view_h + 4,
    );
    let mut scene = match (map, schema) {
        (Some(map), Some(schema)) => {
            let options = MapRenderOptions {
                layers: Vec::new(),
                show_editor_overlays: true,
                animate: false,
                center: Some((0, 0)),
                trap_reveal_timer: 0,
                show_specs: false,
                show_iso_grid: false,
                cursor_tile: None,
                show_npcs: true,
                show_items: true,
                preview: None,
                hidden_entity_layers: Vec::new(),
                walkability: None,
                warp_groups: None,
                warp_visible: true,
                warp_highlight: None,
                warp_landing_preview: Vec::new(),
                spec_opacity: eostudio_render::map::SPEC_OPACITY_DEFAULT,
                marker_opacity: eostudio_render::map::MARKER_OPACITY_DEFAULT,
            };
            let mut hooks = EmptyMapHooks;
            map_scene(
                map,
                schema,
                view,
                &Clock::default(),
                source,
                &options,
                &mut hooks,
            )
        }
        _ => Scene::new(),
    };
    let tile_color = if state.show_before {
        [220, 70, 70]
    } else {
        [255, 140, 0]
    };
    let entity_color = [0, 170, 255];
    let mut seen_tiles = std::collections::BTreeSet::new();
    for change in &state.diff.tiles {
        if seen_tiles.insert((change.x, change.y)) {
            push_tile_diamond(&mut scene, (change.x, change.y), 0, tile_color);
        }
    }
    let mut seen_entities = std::collections::BTreeSet::new();
    for change in &state.diff.entities {
        if seen_entities.insert((change.x, change.y)) {
            push_tile_diamond(&mut scene, (change.x, change.y), 4, entity_color);
        }
    }
    state.scene_lines = scene.lines.len();
    let camera = Camera::at(state.camera.0, state.camera.1, zoom);
    ui[state.viewport].renderer_mut().set_scene(scene, camera);
    ui[state.viewport].invalidate();
    ui[state.before_button].set_checked(state.show_before);
    ui[state.after_button].set_checked(!state.show_before);
    let _ = doc_key;
}

fn push_tile_diamond(scene: &mut Scene, tile: (i32, i32), expand: i32, color: [u8; 3]) {
    let (ox, oy) = tile_to_view((0, 0), tile);
    // Translucent fill so a changed tile stands out even on busy grass or
    // cobblestone, then a thick three-line outline for a crisp border.
    let tint = [
        color[0].saturating_add(45),
        color[1].saturating_add(55),
        color[2].saturating_add(30),
    ];
    for y in (oy + 1)..(oy + 31) {
        let dy = if y <= oy + 16 { y - oy } else { oy + 32 - y };
        let half = (dy * 2).max(0);
        if half > 0 {
            scene.lines.push(Line::new(
                (ox + 32 - half, y),
                (ox + 32 + half, y),
                tint,
                145,
            ));
        }
    }
    for extra in 0..3 {
        let e = expand + extra;
        let top = (ox + 32, oy - e);
        let right = (ox + 64 + e, oy + 16);
        let bottom = (ox + 32, oy + 32 + e);
        let left = (ox - e, oy + 16);
        for (start, end) in [(top, right), (right, bottom), (bottom, left), (left, top)] {
            scene.lines.push(Line::new(start, end, color, 255));
        }
    }
}

/// Focuses the primary control of a semantic diff or history document.
pub(crate) fn focus_document(ui: &mut Ui<Msg>, doc: &GitDoc) {
    match doc {
        GitDoc::Record(record) => ui.focus(record.canvas),
        GitDoc::Map(map) => ui.focus(map.viewport),
        GitDoc::Text(text) => ui.focus(text.memo),
        GitDoc::History(history) => ui.focus(history.list),
    }
}

/// Handles document-local Git diff messages. Returns whether the message was
/// consumed by a diff/history document.
pub(crate) fn handle_message(app: &mut App, ui: &mut Ui<Msg>, message: GitMsg) -> bool {
    match message {
        GitMsg::HistoryActivate { doc, row } => {
            open_commit_diff(app, ui, &doc, row);
            true
        }
        GitMsg::HistoryResize { doc, width } => {
            if let Some(document) = app.documents.iter().find(|document| document.key == doc)
                && let Some(GitDoc::History(history)) = document.git.as_ref()
            {
                let usable = crate::list_style::report_usable_width(
                    ui,
                    history.list,
                    width,
                    history.commits.len(),
                );
                let commit = 84;
                let author = 150;
                let date = 140;
                let summary = (usable - commit - author - date).max(120);
                for (index, column_width) in [commit, summary, author, date].into_iter().enumerate()
                {
                    ui[history.list].set_column_width(index, column_width);
                }
            }
            true
        }
        GitMsg::DiffScroll { doc, delta } => {
            let Some(document) = app.documents.iter_mut().find(|d| d.key == doc) else {
                return true;
            };
            let Some(GitDoc::Record(record)) = document.git.as_mut() else {
                return true;
            };
            let rows = record.diff.fields.len() as i32;
            let max_scroll =
                (rows * RECORD_ROW_HEIGHT + RECORD_HEADER_HEIGHT - record.size.1 + 8).max(0);
            record.scroll = (record.scroll - delta * 3 * RECORD_ROW_HEIGHT).clamp(0, max_scroll);
            redraw_record_diff(ui, record);
            true
        }
        GitMsg::DiffResize { doc, size } => {
            let Some(document) = app.documents.iter_mut().find(|d| d.key == doc) else {
                return true;
            };
            let Some(GitDoc::Record(record)) = document.git.as_mut() else {
                return true;
            };
            if size.width > 0 && size.height > 0 {
                record.size = (size.width, size.height);
                let rows = record.diff.fields.len() as i32;
                let max_scroll =
                    (rows * RECORD_ROW_HEIGHT + RECORD_HEADER_HEIGHT - record.size.1 + 8).max(0);
                record.scroll = record.scroll.clamp(0, max_scroll);
                redraw_record_diff(ui, record);
            }
            true
        }
        GitMsg::DiffMapSide { doc, before } => {
            update_map_diff(app, ui, &doc, |state, project, source, ui| {
                state.show_before = before;
                rebuild_map_diff(ui, &doc, state, project, source);
            });
            true
        }
        GitMsg::DiffMapResize { doc, size } => {
            update_map_diff(app, ui, &doc, |state, project, source, ui| {
                if size.width <= 0 || size.height <= 0 {
                    return;
                }
                let new_size = (size.width, size.height);
                if state.view_size == new_size {
                    return;
                }
                let zoom = f64::from(state.zoom.max(1));
                let world_x = state.camera.0 + f64::from(state.view_size.0) * 100.0 / (2.0 * zoom);
                let world_y = state.camera.1 + f64::from(state.view_size.1) * 100.0 / (2.0 * zoom);
                state.view_size = new_size;
                state.camera = (
                    world_x - f64::from(new_size.0) * 100.0 / (2.0 * zoom),
                    world_y - f64::from(new_size.1) * 100.0 / (2.0 * zoom),
                );
                rebuild_map_diff(ui, &doc, state, project, source);
            });
            true
        }
        GitMsg::DiffMapZoom { doc, zoom } => {
            update_map_diff(app, ui, &doc, |state, project, source, ui| {
                zoom_diff_map(ui, &doc, state, project, source, zoom, None);
            });
            true
        }
        GitMsg::DiffMapMouse { doc, event } => {
            update_map_diff(app, ui, &doc, |state, project, source, ui| {
                handle_diff_map_mouse(ui, &doc, state, project, source, event);
            });
            true
        }
        GitMsg::DiffMapKey { doc, event } => {
            update_map_diff(app, ui, &doc, |state, project, source, ui| {
                handle_diff_map_key(ui, &doc, state, project, source, &event);
            });
            true
        }
        _ => false,
    }
}

fn update_map_diff(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc_key: &DocKey,
    mut f: impl FnMut(&mut MapDiffDoc, &Project, &crate::bitmap_source::AppBitmapSource, &mut Ui<Msg>),
) {
    let Some(project) = app.open.as_ref().map(|open| open.project.clone()) else {
        return;
    };
    let Some(source) = app.bitmaps.clone() else {
        return;
    };
    let Some(document) = app.documents.iter_mut().find(|d| d.key == *doc_key) else {
        return;
    };
    let Some(GitDoc::Map(state)) = document.git.as_mut() else {
        return;
    };
    f(state, &project, &source, ui);
}

fn handle_diff_map_mouse(
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    state: &mut MapDiffDoc,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    event: MouseEvent,
) {
    let point = (event.position.x, event.position.y);
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            state.drag = Some(MapDrag {
                start_pos: point,
                start_camera: state.camera,
                zoom_percent: state.zoom,
            });
        }
        MouseKind::Down(MouseButton::Middle) | MouseKind::Down(MouseButton::Right) => {
            state.drag = Some(MapDrag {
                start_pos: point,
                start_camera: state.camera,
                zoom_percent: state.zoom,
            });
        }
        MouseKind::Up(_) => {
            state.drag = None;
        }
        MouseKind::Move => {
            if let Some(drag) = state.drag
                && (event.buttons.middle || event.buttons.right || event.buttons.left)
            {
                let dx = point.0.saturating_sub(drag.start_pos.0);
                let dy = point.1.saturating_sub(drag.start_pos.1);
                let camera = pan_camera_for_drag(drag.start_camera, drag.zoom_percent, dx, dy);
                if camera != state.camera {
                    state.camera = camera;
                    rebuild_map_diff(ui, doc, state, project, source);
                }
            }
        }
        MouseKind::Wheel(delta) if delta != 0 => {
            zoom_diff_map_at(ui, doc, state, project, source, delta.signum(), point);
        }
        MouseKind::WheelPixels { y, .. } if y != 0.0 => {
            let direction = if y > 0.0 { 1 } else { -1 };
            zoom_diff_map_at(ui, doc, state, project, source, direction, point);
        }
        MouseKind::HorizontalWheel(delta) if delta != 0 => {
            zoom_diff_map_at(ui, doc, state, project, source, delta.signum(), point);
        }
        MouseKind::Zoom { delta, .. } if delta != 0.0 => {
            let direction = if delta > 0.0 { 1 } else { -1 };
            zoom_diff_map_at(ui, doc, state, project, source, direction, point);
        }
        _ => {}
    }
}

fn zoom_diff_map_at(
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    state: &mut MapDiffDoc,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    direction: i32,
    point: (i32, i32),
) {
    if direction == 0 {
        return;
    }
    let target = if direction > 0 {
        next_zoom_in(state.zoom)
    } else {
        next_zoom_out(state.zoom)
    };
    zoom_diff_map(
        ui,
        doc,
        state,
        project,
        source,
        target,
        Some((f64::from(point.0), f64::from(point.1))),
    );
}

fn zoom_diff_map(
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    state: &mut MapDiffDoc,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    zoom: u16,
    anchor: Option<(f64, f64)>,
) {
    let new_zoom = normalize_zoom(zoom);
    if state.zoom == new_zoom {
        return;
    }
    let anchor = anchor.unwrap_or((
        f64::from(state.view_size.0.max(1)) / 2.0,
        f64::from(state.view_size.1.max(1)) / 2.0,
    ));
    state.camera = zoom_camera_around(state.camera, state.zoom, new_zoom, anchor);
    state.zoom = new_zoom;
    rebuild_map_diff(ui, doc, state, project, source);
}

fn handle_diff_map_key(
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    state: &mut MapDiffDoc,
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    event: &KeyEvent,
) {
    if !event.pressed {
        return;
    }
    match event.key {
        BevelKey::Char('+') | BevelKey::Char('=') => {
            let target = next_zoom_in(state.zoom);
            zoom_diff_map(ui, doc, state, project, source, target, None);
        }
        BevelKey::Char('-') => {
            let target = next_zoom_out(state.zoom);
            zoom_diff_map(ui, doc, state, project, source, target, None);
        }
        BevelKey::Char('0') => {
            zoom_diff_map(ui, doc, state, project, source, ZOOM_DEFAULT, None);
        }
        BevelKey::Char('b' | 'B') => {
            state.show_before = !state.show_before;
            rebuild_map_diff(ui, doc, state, project, source);
        }
        _ => {}
    }
}

fn format_commit_time(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rem = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        rem / 3_600,
        (rem % 3_600) / 60
    )
}

/// Returns whether `point` (form-client coordinates) lies inside the active record
/// editor; used to dispatch the editor context menu.
pub(crate) fn editor_contains_point(
    app: &App,
    ui: &Ui<Msg>,
    point: bevel::Point,
) -> Option<(String, Key)> {
    let active = ui[app.dock].active_document_id().map(str::to_owned);
    let document = app.documents.iter().find(|document| {
        document.open
            && document.editor.is_some()
            && active
                .as_deref()
                .is_some_and(|id| document.key.panel_id() == id)
    })?;
    let editor = document.editor.as_ref()?;
    let rect = ui.widget_rect(editor.root)?;
    let origin = ui.form_client_origin(app.form)?;
    let rect = rect.translate(bevel::Point::new(-origin.x, -origin.y));
    if !rect.contains(point) {
        return None;
    }
    let DocKey::Record { table, key } = &document.key else {
        return None;
    };
    Some((table.clone(), key.clone()))
}

/// The unified diff text for a text diff; exposed for tests.
#[allow(dead_code)]
pub(crate) fn text_diff_for_test(diff: &TextDiff) -> String {
    unified_text(diff)
}

/// Builds a size helper for record diff tests.
#[allow(dead_code)]
pub(crate) fn record_size(size: Size) -> (i32, i32) {
    (size.width, size.height)
}
