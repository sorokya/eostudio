//! Quest editor documents (M8 C, DESIGN.md §6.6).
//!
//! A quest source (`quests/<key>.oqf|.eqf`) opens as a bevel `Memo` with catalogue-driven
//! highlighting, reference chips, diagnostic squiggles, completion and signature hints,
//! F12 go-to-state, Shift+F12 references, F2 state rename, document undo/redo and save.
//! The language core is `eostudio-quest`; project lookups go through B's
//! [`eostudio_core::quest::ProjectQuestEnv`] via the small icon-carrying wrapper in [`env`].

mod env;
pub(crate) mod graph;
mod highlight;
pub(crate) mod issues;
pub(crate) mod new_quest;
pub(crate) mod pick;
pub(crate) mod refs;
pub(crate) mod side;
pub(crate) mod translate;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use bevel::{
    Align, Bevel, Button, Canvas, ColorRole, Column, CompletionContext,
    CompletionItem as BevelCompletionItem, CompletionKind, CompletionStyle, DockPanel, Edit,
    FormId, Handle, Key as BevelKey, KeyEvent, Label, ListItem, ListView, ListViewStyle, Memo,
    ModalResult, MouseButton, MouseKind, PageControl, Panel, Point, Rect, ScrollBar, ScrollBars,
    Signature, SignatureContext, TabSheet, Ui,
};
use eostudio_core::edit::{Command as EditCommand, RecordRef, UndoStack};
use eostudio_core::keys::Key;
use eostudio_core::project::{Project, QuestDialect as CoreQuestDialect, QuestSource};
use eostudio_quest::{
    Analysis, CallKind, Catalog, CompletionContext as QuestCompletionContext, CompletionItemKind,
    Dialect, ParamType, QuestEnv as _, StateOccurrence, StateOccurrenceKind, TextEdit, analyze,
    complete, find_references, goto_state, parse, rename_state, signature_help, state_at,
};

use crate::app::App;
use crate::app_colors::AppColors;
use crate::documents::{DocKey, Document, document_title};
use crate::msg::{Msg, QuestMsg};
use crate::shell::status;

pub(crate) use env::QuestEnvData;
use env::QuestEnvView;
use graph::QuestGraph;
pub(crate) use pick::{
    QuestPickSession, apply_thumb_ready as apply_picker_thumb_ready,
    picker_widget as quest_picker_widget,
};
pub use translate::QuestTranslationDialog;

/// The line ending an opened quest file used, preserved on save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn detect(text: &str) -> Self {
        if text.contains("\r\n") {
            Self::CrLf
        } else {
            Self::Lf
        }
    }

    /// The editor always works on LF text.
    pub fn normalize(text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n")
    }

    pub fn encode(self, text: &str) -> String {
        let lf = Self::normalize(text);
        match self {
            Self::Lf => lf,
            Self::CrLf => lf.replace('\n', "\r\n"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Insert,
    Delete,
}

/// The last single-character edit, used to group typing and deletions into word steps.
#[derive(Debug, Clone, Copy)]
struct LastEdit {
    kind: EditKind,
    end: usize,
    ch: char,
}

const MONO_FONT: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/bevel-mono.bvf");
/// WGL4 sans face for the graph hint: the Classic UI face is Windows-1252 only and lacks
/// U+2212 MINUS SIGN, which the hint must show as a real character.
const HINT_FONT: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/bevel-xp-sans.bvf");

/// The completion item that opens the M5 coordinate picker for a coordinate argument.
pub const PICK_ON_MAP_LABEL: &str = "Pick on Map\u{2026}";

/// One undo/redo snapshot of a quest document, including its dialect and caret.
#[derive(Debug, Clone)]
pub struct QuestSnapshot {
    pub text: String,
    pub dialect: Dialect,
    pub caret: Option<usize>,
}

/// An in-progress left-drag on the state graph canvas.
#[derive(Debug, Clone)]
pub struct GraphDrag {
    start: Point,
    pan: (f32, f32),
    pressed: Option<usize>,
    moved: bool,
}

/// One open quest document's state.
pub struct QuestDoc {
    pub key: Key,
    pub dialect: Dialect,
    pub memo: Handle<Memo<Msg>>,
    pub data: Arc<Mutex<Arc<QuestEnvData>>>,
    pub current: String,
    pub saved: String,
    pub saved_dialect: Dialect,
    pub undo: Vec<QuestSnapshot>,
    pub redo: Vec<QuestSnapshot>,
    pub analysis: Analysis,
    pub snapshot_revision: u64,
    pub pending_pick: Option<QuestPickRequest>,
    pub rename: Option<QuestRenameDialog>,
    pub reference_list: Option<QuestReferenceList>,
    /// Header widgets and optional metadata (M8 D).
    pub pages: Handle<PageControl<Msg>>,
    pub title_edit: Handle<Edit<Msg>>,
    pub dialect_label: Handle<Label>,
    pub title_label: Handle<Label>,
    pub translate_button: Handle<Button<Msg>>,
    pub side_button: Handle<Button<Msg>>,
    /// The right-hand states and used-references panel.
    pub side: side::QuestSide,
    /// Explicit user show/hide preference remembered per project, if any.
    pub side_pref: Option<bool>,
    /// The source editor's last laid-out client width.
    pub doc_width: i32,
    /// Line ending used by the opened file (preserved on save).
    pub line_ending: LineEnding,
    /// Last known caret character index.
    pub caret: usize,
    /// Last single-character edit, for word-level undo grouping.
    last_edit: Option<LastEdit>,
    /// Enriched editor issues (diagnostics, missing references, raw numbers), shared with
    /// the memo's context menu and Ctrl+. handler.
    pub issues: Vec<issues::QuestIssue>,
    pub issue_meta: Arc<Mutex<Vec<issues::QuestIssue>>>,
    /// Reference metadata aligned with the memo's chips, shared with hover and menus.
    pub chip_refs: Vec<highlight::ChipRef>,
    pub chip_meta: Arc<Mutex<Vec<highlight::ChipRef>>>,
    /// The latest analysis, shared with the memo's link lookup and context menu.
    pub analysis_meta: Arc<Mutex<Arc<Analysis>>>,
    /// Whether the quest undo/redo stacks have entries, shared with the context menu.
    pub history_meta: Arc<Mutex<(bool, bool)>>,
    /// Read-only state-flow graph tab state (M8 D).
    pub active_tab: usize,
    pub graph_canvas: Handle<Canvas<Msg>>,
    pub graph_hbar: Handle<ScrollBar<Msg>>,
    pub graph_vbar: Handle<ScrollBar<Msg>>,
    pub graph_zoom_label: Handle<Label>,
    pub graph_zoom_out: Handle<Button<Msg>>,
    pub graph_zoom_in: Handle<Button<Msg>>,
    pub graph_zoom_fit: Handle<Button<Msg>>,
    pub graph: QuestGraph,
    pub graph_pan: (f32, f32),
    pub graph_zoom: f32,
    pub graph_fitted: bool,
    pub graph_user_interacted: bool,
    pub graph_size: (i32, i32),
    pub graph_drag: Option<GraphDrag>,
    /// The graph needs rebuilding the next time its tab is shown.
    pub graph_stale: bool,
    pub selected_state: Option<usize>,
    pub hover_state: Option<usize>,
    pub hover_edge: Option<usize>,
    /// Screen-space link rectangles from the last graph paint.
    pub graph_links: Vec<graph::GraphLinkHit>,
}

impl std::fmt::Debug for QuestDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuestDoc")
            .field("key", &self.key)
            .field("dialect", &self.dialect)
            .field(
                "dirty",
                &(self.current != self.saved || self.dialect != self.saved_dialect),
            )
            .field("undo", &self.undo.len())
            .field("redo", &self.redo.len())
            .field("active_tab", &self.active_tab)
            .finish_non_exhaustive()
    }
}

impl QuestDoc {
    fn snapshot(&self) -> Arc<QuestEnvData> {
        self.data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }
}

/// A pending coordinate-picker request captured from the call at the caret.
#[derive(Debug, Clone)]
pub struct QuestPickRequest {
    call_start: usize,
    call_end: usize,
    name_end: usize,
    args: Vec<(usize, usize)>,
    map_index: Option<usize>,
    x_index: usize,
    y_index: usize,
    arg_count: usize,
}

/// The open F2 rename-state dialog.
pub struct QuestRenameDialog {
    pub validation: Handle<Label>,
    pub ok: Handle<Button<Msg>>,
    pub old_name: String,
    pub text: String,
}

impl std::fmt::Debug for QuestRenameDialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuestRenameDialog")
            .field("old_name", &self.old_name)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

/// The open Shift+F12 references list.
pub struct QuestReferenceList {
    pub form: FormId,
    pub state: String,
    pub occurrences: Vec<StateOccurrence>,
}

impl std::fmt::Debug for QuestReferenceList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuestReferenceList")
            .field("state", &self.state)
            .field("occurrences", &self.occurrences.len())
            .finish_non_exhaustive()
    }
}

fn char_index_for_byte(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    text[..byte].chars().count()
}

fn byte_for_char_index(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map_or(text.len(), |(byte, _)| byte)
}

/// Collapses a multi-line graph hover description into one short status line.
fn one_line_hint(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{00b7} ")
}

fn doc_index(app: &App, key: &DocKey) -> Option<usize> {
    app.documents
        .iter()
        .position(|document| &document.key == key)
}

fn core_dialect(dialect: Dialect) -> CoreQuestDialect {
    match dialect {
        Dialect::Original => CoreQuestDialect::Original,
        Dialect::EoPlus => CoreQuestDialect::EoPlus,
    }
}

fn dialect_label(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Original => "Original (.oqf)",
        Dialect::EoPlus => "EO+ (.eqf)",
    }
}

fn write_project_source(
    app: &mut App,
    key: &Key,
    dialect: Dialect,
    text: &str,
    line_ending: LineEnding,
) -> Option<u64> {
    let key = key.clone();
    let new_source = QuestSource {
        dialect: core_dialect(dialect),
        text: line_ending.encode(text),
    };
    let revision = app.edit_project(|project, refs| {
        if let Some(old) = project.quests.get(&key).cloned()
            && old != new_source
        {
            let command = EditCommand::SetQuestSource {
                key: key.clone(),
                old,
                new: new_source.clone(),
            };
            let _ = command.apply(project, refs);
        }
        project.recompute_dirty();
        project.revision()
    })?;
    Some(revision)
}

fn refresh_presentation(ui: &mut Ui<Msg>, doc: &mut QuestDoc) {
    let snapshot = doc.snapshot();
    let Some(env) = snapshot.env() else {
        return;
    };
    let analysis = analyze(&doc.current, doc.dialect, env.catalog(), Some(&env));
    let occurrences = refs::occurrences(&analysis, &env);
    let issues = issues::build(&analysis, &env, &occurrences);
    let colors = AppColors::from_scheme(ui.scheme());
    let highlighter = highlight::highlighter(&analysis, &env, colors);
    let decorations = highlight::decorations_for_source(&issues, analysis.source(), &colors);
    let (chips, chip_refs) = highlight::chips(&analysis, &env, &occurrences, &colors);
    side::sync(
        ui,
        &mut doc.side,
        doc.dialect,
        &analysis,
        &env,
        &occurrences,
    );
    doc.analysis = analysis;
    *doc.analysis_meta
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Arc::new(doc.analysis.clone());
    *doc.history_meta
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = (!doc.undo.is_empty(), !doc.redo.is_empty());
    doc.issues = issues;
    doc.chip_refs = chip_refs;
    *doc.issue_meta
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = doc.issues.clone();
    *doc.chip_meta
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = doc.chip_refs.clone();
    ui[doc.memo].set_highlighter(Some(highlighter));
    ui[doc.memo].set_decorations(decorations);
    ui[doc.memo].set_chips(chips);
}

fn rebuild_graph(ui: &mut Ui<Msg>, doc: &mut QuestDoc) {
    let snapshot = doc.snapshot();
    let Some(env) = snapshot.env() else {
        return;
    };
    let project = snapshot.project_arc();
    let measure = |text: &str| ui.text_size(text, false).width;
    doc.graph = QuestGraph::build(
        &doc.current,
        doc.dialect,
        &doc.analysis,
        project.as_deref(),
        Some(&env),
        &measure,
    );
    if let Some(selected) = doc.selected_state
        && selected >= doc.graph.nodes.len()
    {
        doc.selected_state = None;
    }
    if let Some(edge) = doc.hover_edge
        && edge >= doc.graph.edges.len()
    {
        doc.hover_edge = None;
    }
    if doc.graph_size.0 > 0 && doc.graph_size.1 > 0 {
        doc.graph
            .layout_for_canvas(doc.graph_size.0, doc.graph_size.1);
    }
    if (!doc.graph_fitted || !doc.graph_user_interacted)
        && doc.graph_size.0 > 0
        && doc.graph_size.1 > 0
    {
        let (pan, zoom) = graph::initial_view(&doc.graph, doc.graph_size.0, doc.graph_size.1);
        doc.graph_pan = pan;
        doc.graph_zoom = zoom;
        doc.graph_fitted = true;
    }
    redraw_graph(ui, doc);
}

fn redraw_graph(ui: &mut Ui<Msg>, doc: &mut QuestDoc) {
    let canvas = doc.graph_canvas;
    let graph = &doc.graph;
    let pan = doc.graph_pan;
    let zoom = doc.graph_zoom;
    let selected = doc.selected_state;
    let hover = doc.hover_state;
    let hover_edge = doc.hover_edge;
    let canvas_size = doc.graph_size;
    let colors = AppColors::from_scheme(ui.scheme());
    let measure = |text: &str, bold: bool| ui.text_size(text, bold).width;
    let paint = graph::prepare(
        graph,
        pan,
        zoom,
        selected,
        hover,
        hover_edge,
        canvas_size,
        &measure,
        &colors,
    );
    let links = paint.links.clone();
    ui[canvas].set_color(Some(colors.graph_background));
    ui[canvas].draw(move |drawing| {
        graph::draw_prepared(drawing, &paint);
    });
    doc.graph_links = links;
    sync_graph_scrollbars(ui, doc);
}

/// Rebuilds the quest editor's scheme-colored highlighter, decorations, chips
/// and graph after a theme or color scheme change.
pub(crate) fn refresh_theme(ui: &mut Ui<Msg>, doc: &mut QuestDoc) {
    use eostudio::icons::{Icon, image};
    ui[doc.graph_zoom_out].set_image(Some(image(Icon::ZoomOut)));
    ui[doc.graph_zoom_in].set_image(Some(image(Icon::ZoomIn)));
    ui[doc.graph_zoom_fit].set_image(Some(image(Icon::ZoomActual)));
    refresh_presentation(ui, doc);
    redraw_graph(ui, doc);
}

const GRAPH_SCROLL_MARGIN: f32 = 24.0;

fn sync_graph_scrollbars(ui: &mut Ui<Msg>, doc: &QuestDoc) {
    let (width, height) = doc.graph_size;
    if width <= 1 || height <= 1 {
        return;
    }
    let page_x = width.max(1);
    let page_y = height.max(1);
    let content_w = doc.graph.width * doc.graph_zoom + 2.0 * GRAPH_SCROLL_MARGIN;
    let content_h = doc.graph.height * doc.graph_zoom + 2.0 * GRAPH_SCROLL_MARGIN;
    let total_x = (content_w.max(page_x as f32)).ceil() as i32;
    let total_y = (content_h.max(page_y as f32)).ceil() as i32;
    let pos_x = (-doc.graph_pan.0 + GRAPH_SCROLL_MARGIN)
        .round()
        .clamp(0.0, (total_x - page_x).max(0) as f32) as i32;
    let pos_y = (-doc.graph_pan.1 + GRAPH_SCROLL_MARGIN)
        .round()
        .clamp(0.0, (total_y - page_y).max(0) as f32) as i32;
    let chart_scrollable_x = content_w > page_x as f32 + 1.0;
    let chart_scrollable_y = content_h > page_y as f32 + 1.0;
    let hbar = doc.graph_hbar;
    let vbar = doc.graph_vbar;
    ui[hbar].set_range(total_x, page_x);
    ui[hbar].set_position(pos_x);
    ui[hbar].set_enabled(chart_scrollable_x);
    ui[vbar].set_range(total_y, page_y);
    ui[vbar].set_position(pos_y);
    ui[vbar].set_enabled(chart_scrollable_y);
    let zoom_label = doc.graph_zoom_label;
    ui[zoom_label].set_caption(format!("{:.0}%", doc.graph_zoom * 100.0));
}

fn clamp_graph_pan(doc: &mut QuestDoc) {
    let (vw, vh) = doc.graph_size;
    if vw <= 0 || vh <= 0 {
        return;
    }
    let graph_w = doc.graph.width * doc.graph_zoom;
    let graph_h = doc.graph.height * doc.graph_zoom;
    let margin = GRAPH_SCROLL_MARGIN;
    let min_x = margin - graph_w;
    let max_x = vw as f32 - margin;
    if min_x <= max_x {
        doc.graph_pan.0 = doc.graph_pan.0.clamp(min_x, max_x);
    } else {
        doc.graph_pan.0 = (vw as f32 - graph_w) / 2.0;
    }
    let min_y = margin - graph_h;
    let max_y = vh as f32 - margin;
    if min_y <= max_y {
        doc.graph_pan.1 = doc.graph_pan.1.clamp(min_y, max_y);
    } else {
        doc.graph_pan.1 = (vh as f32 - graph_h) / 2.0;
    }
}

/// The `questname "..."` string from the parsed source, used as the title when
/// no metadata title override is set.
fn source_quest_name(doc: &QuestDoc) -> Option<String> {
    doc.analysis
        .ast()
        .main
        .as_ref()
        .and_then(|main| main.quest_name.as_ref())
        .map(|name| name.value.trim().to_owned())
        .filter(|name| !name.is_empty())
}

fn dialect_detail(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Original => "Original quest format (.oqf)",
        Dialect::EoPlus => "EO+ quest format (.eqf)",
    }
}

fn sync_header(ui: &mut Ui<Msg>, doc: &mut QuestDoc, project: &Project) {
    if ui[doc.title_label].caption() != "Title:" {
        ui[doc.title_label].set_caption("Title:");
    }
    let detail = dialect_detail(doc.dialect);
    if ui[doc.dialect_label].caption() != detail {
        ui[doc.dialect_label].set_caption(detail);
    }
    let button_text = match doc.dialect {
        Dialect::Original => "Translate to EO+\u{2026}",
        Dialect::EoPlus => "Translate to Original\u{2026}",
    };
    if ui[doc.translate_button].caption() != button_text {
        ui[doc.translate_button].set_caption(button_text);
    }
    let meta = project
        .quest_meta
        .get(&doc.key)
        .cloned()
        .unwrap_or_default();
    let title = if meta.title.trim().is_empty() {
        source_quest_name(doc).unwrap_or_default()
    } else {
        meta.title
    };
    if ui[doc.title_edit].text() != title {
        ui[doc.title_edit].set_text(title);
    }
}

/// Arranges the slim header row for the editor width: `Title:` label, a title edit about
/// 40 characters wide that shrinks when narrow, the format in grey, and the buttons at the
/// right end.
fn layout_header(ui: &mut Ui<Msg>, doc: &QuestDoc, width: i32) {
    let width = width.max(360);
    let margin = 12;
    let label_w = 34;
    let title_x = margin + label_w + 6;
    let translate_caption = ui[doc.translate_button].caption().to_owned();
    let side_caption = ui[doc.side_button].caption().to_owned();
    let translate_w = (ui.text_size(&translate_caption, false).width + 26).max(130);
    let side_w = (ui.text_size(&side_caption, false).width + 26).max(118);
    let gap = 8;
    let translate_x = width - margin - translate_w;
    let side_x = (translate_x - gap - side_w).max(title_x + 100);
    let format = dialect_detail(doc.dialect);
    let format_w = ui.text_size(format, false).width.max(40);
    let sample = "The quick brown fox jumps over the lazy dog";
    let avg = (ui.text_size(sample, false).width / sample.chars().count().max(1) as i32).max(1);
    let desired_edit = avg * 40 + 12;
    let available = (side_x - 8 - format_w - 12 - title_x).max(60);
    let edit_w = desired_edit.min(available).max(60);
    let format_x = title_x + edit_w + 12;
    ui[doc.title_label].set_bounds(margin, 7, label_w, 15);
    ui[doc.title_edit].set_bounds(title_x, 4, edit_w, 21);
    ui[doc.dialect_label].set_bounds(format_x, 8, format_w, 15);
    ui[doc.side_button].set_bounds(side_x, 4, side_w, 22);
    ui[doc.translate_button].set_bounds(translate_x, 4, translate_w, 22);
}

fn is_dirty(doc: &QuestDoc) -> bool {
    doc.current != doc.saved || doc.dialect != doc.saved_dialect
}

fn call_template(
    catalog: &eostudio_quest::Catalog,
    kind: CompletionItemKind,
    label: &str,
) -> Option<String> {
    let call_kind = match kind {
        CompletionItemKind::Action => CallKind::Action,
        CompletionItemKind::Rule => CallKind::Rule,
        _ => return None,
    };
    let entry = catalog.entry(call_kind, label)?;
    let rendered: Vec<String> = entry
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let default = if param.optional {
                param.default.clone().unwrap_or_default()
            } else {
                String::new()
            };
            format!("${{{index_unique}:{default}}}", index_unique = index + 1)
        })
        .collect();
    Some(format!("{}({})", entry.name, rendered.join(", ")))
}

pub(crate) fn completion_source(
    _doc: Key,
    dialect: Dialect,
    data: Arc<Mutex<Arc<QuestEnvData>>>,
) -> impl Fn(&CompletionContext<'_>) -> Vec<BevelCompletionItem> + Send + Sync + 'static {
    move |context: &CompletionContext<'_>| {
        let snapshot = data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let Some(env) = snapshot.env() else {
            return Vec::new();
        };
        let offset = byte_for_char_index(context.text, context.caret);
        let result = complete(context.text, offset, dialect, env.catalog(), Some(&env));
        let replace_start = char_index_for_byte(context.text, result.replace.start);
        let replace_end = char_index_for_byte(context.text, result.replace.end);
        let reference_param = match &result.context {
            QuestCompletionContext::Argument {
                param: Some(param), ..
            } if param.is_reference() => Some(*param),
            _ => None,
        };
        let mut items = Vec::new();
        if let Some(param) = reference_param {
            let Some(kind) = param.ref_kind() else {
                return Vec::new();
            };
            let lower = context.prefix.to_lowercase();
            let stripped = lower
                .strip_prefix('@')
                .map(|rest| rest.split_once(':').map(|(_, key)| key).unwrap_or(rest))
                .unwrap_or(&lower);
            let mut candidates = env.list_keys(param);
            candidates.sort_by(|left, right| {
                let left_name = left
                    .display
                    .as_deref()
                    .unwrap_or(left.key.as_str())
                    .to_lowercase();
                let right_name = right
                    .display
                    .as_deref()
                    .unwrap_or(right.key.as_str())
                    .to_lowercase();
                left_name
                    .cmp(&right_name)
                    .then_with(|| left.key.cmp(&right.key))
            });
            let project = snapshot.project_arc();
            let table = env::table_for_kind(kind);
            for candidate in candidates {
                let display = candidate
                    .display
                    .clone()
                    .unwrap_or_else(|| candidate.key.clone());
                if !reference_matches(stripped, &candidate.key, &display) {
                    continue;
                }
                // All candidates here are one kind, so the kind word is not repeated on
                // every row. Equal display names carry what differs instead.
                let duplicate = project.as_deref().and_then(|project| {
                    Key::new(candidate.key.clone())
                        .ok()
                        .and_then(|key| crate::display::duplicate_detail_for(project, table, &key))
                });
                let text = format!("@{}:{}", kind.name(), candidate.key);
                let mut entry = BevelCompletionItem::new(display.clone(), CompletionKind::Field)
                    .insert(text.clone())
                    .match_text(format!("{text} {display}"))
                    .image(env.icon(kind, &candidate.key))
                    .replace_range(replace_start, replace_end);
                if let Some(detail) = duplicate {
                    entry = entry.detail(detail);
                }
                items.push(entry);
            }
        } else {
            for item in result.items {
                let kind = match item.kind {
                    CompletionItemKind::Keyword => CompletionKind::Keyword,
                    CompletionItemKind::Action => CompletionKind::Method,
                    CompletionItemKind::Rule => CompletionKind::Property,
                    CompletionItemKind::State => CompletionKind::Type,
                    CompletionItemKind::Reference => CompletionKind::Field,
                };
                let mut entry = BevelCompletionItem::new(item.label.clone(), kind);
                if let Some(detail) = item.detail.clone() {
                    entry = entry.detail(detail);
                }
                if let Some(template) = call_template(env.catalog(), item.kind, &item.label) {
                    entry = entry.insert(template).match_text(item.label.clone());
                } else if item.insert_text != item.label {
                    entry = entry.insert(item.insert_text.clone());
                }
                entry = entry.replace_range(replace_start, replace_end);
                if item.kind == CompletionItemKind::Reference
                    && let Some(reference) = eostudio_quest::SymbolicRef::parse(&item.insert_text)
                {
                    let display = item.detail.clone().unwrap_or_else(|| reference.key.clone());
                    entry = entry
                        .image(env.icon(reference.kind, &reference.key))
                        .match_text(format!("{} {}", item.insert_text, display));
                }
                items.push(entry);
            }
        }
        if let QuestCompletionContext::Argument {
            param: Some(param), ..
        } = &result.context
            && param.is_coordinate()
        {
            items.push(
                BevelCompletionItem::new(PICK_ON_MAP_LABEL, CompletionKind::Keyword)
                    .detail("Choose a map tile and insert map, X and Y")
                    .match_text(PICK_ON_MAP_LABEL)
                    .without_insert(),
            );
        }
        items
    }
}

fn signature_source(
    dialect: Dialect,
    data: Arc<Mutex<Arc<QuestEnvData>>>,
) -> impl Fn(&SignatureContext<'_>) -> Vec<Signature> + Send + Sync + 'static {
    move |context: &SignatureContext<'_>| {
        let snapshot = data
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clone();
        let Some(env) = snapshot.env() else {
            return Vec::new();
        };
        let offset = byte_for_char_index(context.text, context.caret);
        let Some(help) = signature_help(context.text, offset, dialect, env.catalog()) else {
            return Vec::new();
        };
        let mut signature = Signature::new(help.name);
        for parameter in &help.parameters {
            signature = signature.parameter(parameter.label.clone());
        }
        let doc = if help.supported {
            format!("{} \u{2014} {}", help.dialect_note, help.doc)
        } else {
            format!(
                "{} \u{2014} not supported in this dialect \u{00b7} {}",
                help.dialect_note, help.doc
            )
        };
        vec![signature.doc(doc)]
    }
}

fn reference_matches(prefix: &str, key: &str, display: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let word_matches = |text: &str| {
        text.split(|ch: char| !ch.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .any(|word| word.to_lowercase().starts_with(prefix))
    };
    key.to_lowercase().starts_with(prefix)
        || display.to_lowercase().starts_with(prefix)
        || word_matches(key)
        || word_matches(display)
}

fn key_hook(doc: DocKey) -> impl Fn(&KeyEvent) -> Option<Msg> + 'static {
    move |event: &KeyEvent| {
        if !event.pressed {
            return None;
        }
        let command = event.modifiers.command();
        let alt = event.modifiers.alt;
        let shift = event.modifiers.shift;
        if !event.modifiers.ctrl && !alt && !event.modifiers.logo {
            match event.key {
                BevelKey::F(12) if shift => {
                    return Some(Msg::Quest(QuestMsg::FindReferences {
                        doc: doc.clone(),
                        offset: None,
                    }));
                }
                BevelKey::F(12) => {
                    return Some(Msg::Quest(QuestMsg::GotoState {
                        doc: doc.clone(),
                        offset: None,
                    }));
                }
                BevelKey::F(2) => {
                    return Some(Msg::Quest(QuestMsg::RenameState {
                        doc: doc.clone(),
                        offset: None,
                    }));
                }
                _ => {}
            }
        }
        if command && !alt && event.key == BevelKey::Enter {
            return Some(Msg::Quest(QuestMsg::ChangeAtCaret { doc: doc.clone() }));
        }
        if command && !alt && event.key == BevelKey::Char('.') {
            return Some(Msg::Quest(QuestMsg::QuickFix { doc: doc.clone() }));
        }
        if alt && !event.modifiers.ctrl && !event.modifiers.logo && event.key == BevelKey::Down {
            return Some(Msg::Quest(QuestMsg::ChangeAtCaret { doc: doc.clone() }));
        }
        None
    }
}

/// Resolves the `quests/<key>` document and builds the editor panel.
pub fn open_quest_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let DocKey::Quest(quest_key) = key else {
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(source) = open.project.quests.get(quest_key).cloned() else {
        return;
    };
    let meta = open
        .project
        .quest_meta
        .get(quest_key)
        .cloned()
        .unwrap_or_default();
    let project = open.project.clone();
    let project_key = crate::settings::Settings::project_key(&open.path);
    let prefs = app
        .settings
        .quest_side_panels
        .get(&project_key)
        .cloned()
        .unwrap_or_default();
    let dialect = env::dialect_of(&source);
    let line_ending = LineEnding::detect(&source.text);
    let text = LineEnding::normalize(&source.text);
    let revision = project.revision();
    let snapshot = Arc::new(env::QuestEnvData::new(
        project.clone(),
        app.ref_ui.service(),
        app.bitmaps.clone(),
    ));
    let data = Arc::new(Mutex::new(snapshot.clone()));
    let chip_meta: Arc<Mutex<Vec<highlight::ChipRef>>> = Arc::new(Mutex::new(Vec::new()));
    let issue_meta: Arc<Mutex<Vec<issues::QuestIssue>>> = Arc::new(Mutex::new(Vec::new()));
    let analysis_meta: Arc<Mutex<Arc<Analysis>>> = Arc::new(Mutex::new(Arc::new(Analysis {
        parsed: parse("", dialect),
        diagnostics: Vec::new(),
    })));
    let link_meta = analysis_meta.clone();
    let history_meta: Arc<Mutex<(bool, bool)>> = Arc::new(Mutex::new((false, false)));
    let menu_history = history_meta.clone();
    let title = document_title(Some(&project), key);
    let id = key.panel_id();
    let doc_key = key.clone();
    let link_doc = doc_key.clone();
    let quest_key_capture = quest_key.clone();
    let mono = bevel::Font::from_bytes(MONO_FONT).ok();
    let chip_tip_data = data.clone();
    let chip_tip_meta = chip_meta.clone();
    let menu_doc = doc_key.clone();
    let menu_chips = chip_meta.clone();
    let menu_issues = issue_meta.clone();
    let menu_analysis = analysis_meta.clone();
    let mut body = Memo::new(text.clone())
        .with_accessible_name("Quest source")
        .word_wrap(false)
        .line_numbers(true)
        .with_scroll_bars(ScrollBars::Both)
        .want_tab(true)
        .auto_indent(true)
        .auto_close_braces(true)
        .indent_unit("\t")
        .line_comment("// ")
        .completion_style(CompletionStyle::IntelliSense)
        .completion_rows(10)
        .completion_source(completion_source(
            quest_key_capture.clone(),
            dialect,
            data.clone(),
        ))
        .signature_source(signature_source(dialect, data.clone()))
        .auto_completion(true)
        .auto_completion_triggers("(:, @")
        .on_key(key_hook(doc_key.clone()))
        .link_at(move |byte| {
            let analysis = link_meta
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let occurrence = state_at(&analysis.parsed, byte)?;
            if !(occurrence.span.start <= byte && byte < occurrence.span.end) {
                return None;
            }
            analysis
                .ast()
                .state(analysis.dialect(), &occurrence.state)?;
            Some((occurrence.span.start, occurrence.span.end))
        })
        .on_link_click(move |byte| {
            Msg::Quest(QuestMsg::LinkClick {
                doc: link_doc.clone(),
                byte,
            })
        })
        .on_chip_click({
            let doc = doc_key.clone();
            move |event| {
                Msg::Quest(QuestMsg::ChipClick {
                    doc: doc.clone(),
                    event,
                })
            }
        })
        .on_caret({
            let doc = doc_key.clone();
            move |caret| {
                Msg::Quest(QuestMsg::CaretMoved {
                    doc: doc.clone(),
                    caret,
                })
            }
        })
        .chip_tooltip(move |index| {
            let chip = chip_tip_meta
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .get(index)
                .cloned()?;
            let snapshot = chip_tip_data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone();
            let env = snapshot.env()?;
            env.record_card(chip.kind, &chip.key)
        })
        .context_menu_edit_commands(false)
        .context_menu_items(move |info, _point| {
            context_menu_items_for(
                &menu_doc,
                info,
                &menu_chips,
                &menu_issues,
                &menu_analysis,
                &menu_history,
            )
        })
        .on_completion({
            let doc = doc_key.clone();
            move |text| {
                Msg::Quest(QuestMsg::CompletionAccepted {
                    doc: doc.clone(),
                    text,
                })
            }
        })
        .on_change({
            let doc = doc_key.clone();
            move |text| {
                Msg::Quest(QuestMsg::TextChanged {
                    doc: doc.clone(),
                    text,
                })
            }
        });
    if let Some(mono) = mono {
        body = body.font(mono).font_size(10);
    }

    let content = Panel::new().bevel_outer(Bevel::None);
    let (panel, root) = ui.dock_document(
        app.dock,
        DockPanel::new(title.as_str())
            .id(id)
            .with_hint(format!("Key: {}", quest_key.as_str())),
        content,
    );

    // Slim one-row editor header: one title (label + edit), format in grey, buttons right.
    let header_panel = ui.add(
        root,
        Panel::new()
            .bevel_outer(Bevel::None)
            .align(Align::Top)
            .bounds(0, 0, 0, 30),
    );
    let title_label_handle = ui.add(
        header_panel,
        Label::new("Title:")
            .show_accel_char(false)
            .auto_size(false)
            .bounds(12, 7, 34, 15),
    );
    let title_edit = ui.add(
        header_panel,
        Edit::new(meta.title)
            .with_placeholder("Custom title")
            .with_accessible_name("Title")
            .with_hint("Display title; defaults to the questname in the source")
            .max_length(120)
            .bounds(52, 4, 240, 21)
            .on_change({
                let doc = doc_key.clone();
                move |text| {
                    Msg::Quest(QuestMsg::MetaTitle {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let dialect_label_handle = ui.add(
        header_panel,
        Label::new(dialect_detail(dialect))
            .show_accel_char(false)
            .auto_size(false)
            .text_color(ColorRole::GrayText)
            .bounds(304, 8, 170, 15),
    );
    let translate_caption = match dialect {
        Dialect::Original => "Translate to EO+\u{2026}",
        Dialect::EoPlus => "Translate to Original\u{2026}",
    };
    let side_button = ui.add(
        header_panel,
        Button::new("Used in This Quest")
            .toggle(true)
            .checked(prefs.visible.unwrap_or(false))
            .with_accessible_name("Show or hide the Used in This Quest panel")
            .with_hint("Show or hide the states and Used in This Quest panel")
            .bounds(494, 4, 126, 22)
            .on_click(Msg::Quest(QuestMsg::ToggleSide {
                doc: doc_key.clone(),
            })),
    );
    let translate_button = ui.add(
        header_panel,
        Button::new(translate_caption)
            .bounds(628, 4, 122, 22)
            .on_click(Msg::Quest(QuestMsg::TranslateRequest {
                doc: doc_key.clone(),
            })),
    );

    let pages = ui.add(
        root,
        PageControl::new()
            .ctrl_tab_pages(false)
            .with_accessible_name("Quest tabs")
            .align(Align::Client)
            .on_change({
                let doc = doc_key.clone();
                move |index| {
                    Msg::Quest(QuestMsg::TabSelected {
                        doc: doc.clone(),
                        index,
                    })
                }
            }),
    );
    let source_sheet = ui.add(pages, TabSheet::new("Source"));
    let graph_sheet = ui.add(pages, TabSheet::new("State graph"));
    ui.add(
        source_sheet,
        Canvas::new()
            .align(Align::Top)
            .bounds(0, 0, 0, 0)
            .on_resize({
                let doc = doc_key.clone();
                move |size| {
                    Msg::Quest(QuestMsg::Resize {
                        doc: doc.clone(),
                        width: size.width,
                        height: size.height,
                    })
                }
            }),
    );
    let memo = ui.add(
        source_sheet,
        body.align(Align::Client).bounds(0, 0, 640, 200),
    );
    let mut side = side::build(ui, source_sheet, &doc_key);
    let side_width = prefs.width.unwrap_or(280).clamp(180, 520);
    ui[side.panel].set_bounds(0, 0, side_width, 200);
    side.width = side_width;
    let initial_visible = prefs.visible.unwrap_or(false);
    side.visible = initial_visible;
    side::set_visible(ui, &side, initial_visible);
    let graph_toolbar = ui.add(
        graph_sheet,
        Panel::new().align(Align::Top).bounds(0, 0, 640, 28),
    );
    let graph_zoom_out = ui.add(
        graph_toolbar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::ZoomOut))
            .with_accessible_name("Zoom out")
            .with_hint("Zoom out")
            .bounds(6, 3, 24, 22)
            .on_click(Msg::Quest(QuestMsg::GraphZoom {
                doc: doc_key.clone(),
                factor: 1.0 / 1.25,
            })),
    );
    let graph_zoom_in = ui.add(
        graph_toolbar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::ZoomIn))
            .with_accessible_name("Zoom in")
            .with_hint("Zoom in")
            .bounds(34, 3, 24, 22)
            .on_click(Msg::Quest(QuestMsg::GraphZoom {
                doc: doc_key.clone(),
                factor: 1.25,
            })),
    );
    let graph_zoom_fit = ui.add(
        graph_toolbar,
        Button::new("")
            .image(eostudio::icons::image(eostudio::icons::Icon::ZoomActual))
            .with_accessible_name("Fit to Window")
            .with_hint("Fit the state graph to the window (F)")
            .bounds(62, 3, 24, 22)
            .on_click(Msg::Quest(QuestMsg::GraphFit {
                doc: doc_key.clone(),
            })),
    );
    let graph_zoom_label = ui.add(
        graph_toolbar,
        Label::new("100%")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(94, 7, 48, 14),
    );
    let mut graph_hint =
        Label::new("Read-only overview \u{00b7} Drag to move, + and \u{2212} to zoom")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(150, 7, 380, 14);
    if let Ok(font) = bevel::Font::from_bytes(HINT_FONT) {
        graph_hint = graph_hint.font(font).font_size(8);
    }
    ui.add(graph_toolbar, graph_hint);
    let graph_host = ui.add(
        graph_sheet,
        Panel::new().align(Align::Client).bounds(0, 0, 640, 200),
    );
    let graph_canvas = ui.add(
        graph_host,
        Canvas::new()
            .with_accessible_name("Quest state graph")
            .focusable(true)
            .align(Align::Client)
            .color(AppColors::from_scheme(ui.scheme()).graph_background)
            .bounds(0, 0, 640, 200)
            .on_mouse({
                let doc = doc_key.clone();
                move |event| {
                    Some(Msg::Quest(QuestMsg::GraphMouse {
                        doc: doc.clone(),
                        event,
                    }))
                }
            })
            .on_key({
                let doc = doc_key.clone();
                move |event: &KeyEvent| {
                    if !event.pressed
                        || event.modifiers.ctrl
                        || event.modifiers.alt
                        || event.modifiers.logo
                    {
                        return None;
                    }
                    let step = if event.modifiers.shift { 160 } else { 48 };
                    let message = match event.key {
                        BevelKey::Left => QuestMsg::GraphPan {
                            doc: doc.clone(),
                            dx: step,
                            dy: 0,
                        },
                        BevelKey::Right => QuestMsg::GraphPan {
                            doc: doc.clone(),
                            dx: -step,
                            dy: 0,
                        },
                        BevelKey::Up => QuestMsg::GraphPan {
                            doc: doc.clone(),
                            dx: 0,
                            dy: step,
                        },
                        BevelKey::Down => QuestMsg::GraphPan {
                            doc: doc.clone(),
                            dx: 0,
                            dy: -step,
                        },
                        BevelKey::PageUp => QuestMsg::GraphPan {
                            doc: doc.clone(),
                            dx: 0,
                            dy: 220,
                        },
                        BevelKey::PageDown => QuestMsg::GraphPan {
                            doc: doc.clone(),
                            dx: 0,
                            dy: -220,
                        },
                        BevelKey::Home | BevelKey::Char('0' | 'f' | 'F') => {
                            QuestMsg::GraphFit { doc: doc.clone() }
                        }
                        BevelKey::Char('+' | '=') => QuestMsg::GraphZoom {
                            doc: doc.clone(),
                            factor: 1.25,
                        },
                        BevelKey::Char('-') => QuestMsg::GraphZoom {
                            doc: doc.clone(),
                            factor: 1.0 / 1.25,
                        },
                        _ => return None,
                    };
                    Some(Msg::Quest(message))
                }
            })
            .on_resize({
                let doc = doc_key.clone();
                move |size| {
                    Msg::Quest(QuestMsg::GraphResize {
                        doc: doc.clone(),
                        width: size.width,
                        height: size.height,
                    })
                }
            }),
    );
    let graph_hbar = ui.add(
        graph_host,
        ScrollBar::horizontal()
            .with_accessible_name("Scroll graph horizontally")
            .align(Align::Bottom)
            .small_change(24)
            .bounds(0, 0, 400, 16)
            .on_change({
                let doc = doc_key.clone();
                move |pos| {
                    Msg::Quest(QuestMsg::GraphScroll {
                        doc: doc.clone(),
                        horizontal: true,
                        pos,
                    })
                }
            }),
    );
    let graph_vbar = ui.add(
        graph_host,
        ScrollBar::vertical()
            .with_accessible_name("Scroll graph vertically")
            .align(Align::Right)
            .small_change(24)
            .bounds(0, 0, 16, 300)
            .on_change({
                let doc = doc_key.clone();
                move |pos| {
                    Msg::Quest(QuestMsg::GraphScroll {
                        doc: doc.clone(),
                        horizontal: false,
                        pos,
                    })
                }
            }),
    );

    let (analysis, graph) = {
        let default_catalog = Catalog::default_catalog();
        let env = snapshot.env();
        let catalog = env.as_ref().map_or(&default_catalog, |env| env.catalog());
        let analysis = analyze(
            &text,
            dialect,
            catalog,
            env.as_ref().map(|env| env as &dyn eostudio_quest::QuestEnv),
        );
        let measure = |label: &str| ui.text_size(label, false).width;
        let project = snapshot.project_arc();
        let graph = QuestGraph::build(
            &text,
            dialect,
            &analysis,
            project.as_deref(),
            env.as_ref().map(|env| env as &dyn eostudio_quest::QuestEnv),
            &measure,
        );
        (analysis, graph)
    };
    let mut doc = QuestDoc {
        key: quest_key.clone(),
        dialect,
        memo,
        data,
        current: text.clone(),
        saved: text,
        saved_dialect: dialect,
        undo: Vec::new(),
        redo: Vec::new(),
        analysis,
        snapshot_revision: revision,
        pending_pick: None,
        rename: None,
        reference_list: None,
        pages,
        title_edit,
        dialect_label: dialect_label_handle,
        title_label: title_label_handle,
        translate_button,
        side_button,
        side,
        side_pref: prefs.visible,
        doc_width: 0,
        line_ending,
        caret: 0,
        last_edit: None,
        issues: Vec::new(),
        issue_meta,
        chip_refs: Vec::new(),
        chip_meta,
        analysis_meta,
        history_meta,
        active_tab: 0,
        graph_canvas,
        graph_hbar,
        graph_vbar,
        graph_zoom_label,
        graph_zoom_out,
        graph_zoom_in,
        graph_zoom_fit,
        graph,
        graph_pan: (24.0, 24.0),
        graph_zoom: 1.0,
        graph_fitted: false,
        graph_user_interacted: false,
        graph_size: (0, 0),
        graph_drag: None,
        graph_stale: false,
        selected_state: None,
        hover_state: None,
        hover_edge: None,
        graph_links: Vec::new(),
    };
    refresh_presentation(ui, &mut doc);
    sync_header(ui, &mut doc, &project);
    layout_header(ui, &doc, 760);
    rebuild_graph(ui, &mut doc);
    apply_side_visibility(ui, &mut doc);
    side::refresh_layout(ui, &mut doc.side);
    let mut document = Document::new(key.clone(), panel, None, None, None);
    document.quest = Some(doc);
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

fn replace_source(ui: &mut Ui<Msg>, doc: &mut QuestDoc, new_text: &str, caret_byte: Option<usize>) {
    let old_chars: Vec<char> = doc.current.chars().collect();
    let new_chars: Vec<char> = new_text.chars().collect();
    let mut prefix = 0;
    while prefix < old_chars.len()
        && prefix < new_chars.len()
        && old_chars[prefix] == new_chars[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_chars.len().saturating_sub(prefix)
        && suffix < new_chars.len().saturating_sub(prefix)
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let prefix_byte: usize = old_chars[..prefix].iter().map(|ch| ch.len_utf8()).sum();
    let old_suffix_byte: usize = old_chars[old_chars.len() - suffix..]
        .iter()
        .map(|ch| ch.len_utf8())
        .sum();
    let old_end = doc.current.len().saturating_sub(old_suffix_byte);
    let new_middle: String = new_chars[prefix..new_chars.len().saturating_sub(suffix)]
        .iter()
        .collect();
    ui[doc.memo].replace_byte_range(prefix_byte, old_end, &new_middle);
    doc.current = new_text.to_owned();
    if let Some(caret) = caret_byte {
        ui[doc.memo].set_caret_byte(caret);
    }
    doc.caret = ui[doc.memo].caret();
}

fn push_undo(quest: &mut QuestDoc) {
    quest.undo.push(QuestSnapshot {
        text: quest.current.clone(),
        dialect: quest.dialect,
        caret: Some(quest.caret),
    });
    if quest.undo.len() > 500 {
        quest.undo.remove(0);
    }
    quest.redo.clear();
}

fn restore_snapshot(ui: &mut Ui<Msg>, quest: &mut QuestDoc, snapshot: &QuestSnapshot) {
    quest.dialect = snapshot.dialect;
    let caret = snapshot
        .caret
        .map(|caret| ui[quest.memo].byte_at_char(caret));
    replace_source(ui, quest, &snapshot.text, caret);
    quest.last_edit = None;
}

fn unique_access_caption(text: &str, used: &mut BTreeSet<char>) -> String {
    let escaped = text.replace('&', "&&");
    for (index, ch) in escaped.char_indices() {
        if !ch.is_alphanumeric() {
            continue;
        }
        let lower = ch.to_ascii_lowercase();
        if used.insert(lower) {
            let mut out = String::with_capacity(escaped.len() + 1);
            out.push_str(&escaped[..index]);
            out.push('&');
            out.push(ch);
            out.push_str(&escaped[index + ch.len_utf8()..]);
            return out;
        }
    }
    escaped
}

fn context_menu_items_for(
    doc: &DocKey,
    info: bevel::MemoMenuInfo,
    chips: &Arc<Mutex<Vec<highlight::ChipRef>>>,
    issues: &Arc<Mutex<Vec<issues::QuestIssue>>>,
    analysis: &Arc<Mutex<Arc<Analysis>>>,
    history: &Arc<Mutex<(bool, bool)>>,
) -> Vec<bevel::MenuItem<Msg>> {
    use crate::shell::commands::CommandId;
    use bevel::MenuItem;
    let byte = info.byte_index;
    // Reserve the standard command letters before naming the context commands so every
    // item in the popped-up menu has a unique access key.
    let mut used: BTreeSet<char> = ['u', 'r', 't', 'c', 'p', 'd', 'a', 'i']
        .into_iter()
        .collect();
    let mut items: Vec<MenuItem<Msg>> = Vec::new();
    if let Some(index) = info.chip
        && let Some(chip) = chips
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(index)
            .cloned()
    {
        let name = chip.display.clone();
        items.push(
            MenuItem::new(unique_access_caption(&format!("Open '{name}'"), &mut used))
                .with_shortcut(bevel::Shortcut::key(bevel::Key::F(12)))
                .on_click(Msg::Quest(QuestMsg::OpenReference {
                    doc: doc.clone(),
                    kind: chip.kind,
                    key: chip.key.clone(),
                })),
        );
        items.push(
            MenuItem::new(unique_access_caption("Change\u{2026}", &mut used))
                .with_shortcut(crate::shortcuts::command_key(bevel::Key::Enter))
                .on_click(Msg::Quest(QuestMsg::ChangeReference {
                    doc: doc.clone(),
                    span_start: chip.span.start,
                    span_end: chip.span.end,
                    kind: chip.kind,
                    param: chip.param,
                })),
        );
        items.push(
            MenuItem::new(unique_access_caption("Find References", &mut used)).on_click(
                Msg::Quest(QuestMsg::FindUses {
                    doc: doc.clone(),
                    kind: chip.kind,
                    key: chip.key.clone(),
                }),
            ),
        );
        items.push(
            MenuItem::new(unique_access_caption(
                &format!("Show '{name}' in Project Tree"),
                &mut used,
            ))
            .on_click(Msg::Quest(QuestMsg::ShowInProjectTree {
                doc: doc.clone(),
                kind: chip.kind,
                key: chip.key.clone(),
            })),
        );
    } else if let Some(occurrence) = {
        let guard = analysis.lock().unwrap_or_else(|error| error.into_inner());
        state_at(&guard.parsed, info.byte_index).filter(|occurrence| {
            guard
                .ast()
                .state(guard.dialect(), &occurrence.state)
                .is_some()
        })
    } {
        let name = occurrence.state.clone();
        items.push(
            MenuItem::new(unique_access_caption(
                &format!("Go to State '{name}'"),
                &mut used,
            ))
            .with_shortcut(bevel::Shortcut::key(bevel::Key::F(12)))
            .on_click(Msg::Quest(QuestMsg::GotoState {
                doc: doc.clone(),
                offset: Some(byte),
            })),
        );
        items.push(
            MenuItem::new(unique_access_caption("Find References", &mut used))
                .with_shortcut(bevel::Shortcut::new(
                    bevel::Key::F(12),
                    bevel::Modifiers::SHIFT,
                ))
                .on_click(Msg::Quest(QuestMsg::FindReferences {
                    doc: doc.clone(),
                    offset: Some(byte),
                })),
        );
        items.push(
            MenuItem::new(unique_access_caption("Rename State\u{2026}", &mut used))
                .with_shortcut(bevel::Shortcut::key(bevel::Key::F(2)))
                .on_click(Msg::Quest(QuestMsg::RenameState {
                    doc: doc.clone(),
                    offset: Some(byte),
                })),
        );
    }
    let fixes: Vec<issues::QuestFix> = {
        let guard = issues.lock().unwrap_or_else(|error| error.into_inner());
        issues::issues_at(&guard, info.byte_index)
            .into_iter()
            .filter_map(|index| guard.get(index))
            .flat_map(|issue| issue.fixes.iter().cloned())
            .collect()
    };
    if !fixes.is_empty() {
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        for fix in fixes {
            let caption = unique_access_caption(&fix.title, &mut used);
            if let Some(choose) = fix.choose {
                items.push(
                    MenuItem::new(caption).on_click(Msg::Quest(QuestMsg::ChooseAt {
                        doc: doc.clone(),
                        span_start: choose.span_start,
                        span_end: choose.span_end,
                        param: choose.param,
                    })),
                );
            } else if !fix.edits.is_empty() {
                items.push(
                    MenuItem::new(caption).on_click(Msg::Quest(QuestMsg::RunQuickFix {
                        doc: doc.clone(),
                        edits: fix.edits,
                    })),
                );
            }
        }
    }
    if !items.is_empty() {
        items.push(MenuItem::separator());
    }
    let mut insert_reference = MenuItem::new("&Insert Reference\u{2026}")
        .enabled(!info.read_only)
        .on_click(Msg::Quest(QuestMsg::InsertReference { doc: doc.clone() }));
    if let Some(shortcut) = crate::shell::commands::spec_for(CommandId::InsertReference).shortcut {
        insert_reference = insert_reference.with_shortcut(shortcut);
    }
    items.push(insert_reference);
    items.push(MenuItem::separator());
    let (can_undo, can_redo) = *history.lock().unwrap_or_else(|error| error.into_inner());
    for (id, enabled) in [(CommandId::Undo, can_undo), (CommandId::Redo, can_redo)] {
        let mut spec = crate::shell::commands::spec_for(id);
        spec.enabled = enabled;
        items.push(spec.menu_item());
    }
    items.push(MenuItem::separator());
    for (id, enabled) in [
        (CommandId::Cut, info.has_selection && !info.read_only),
        (CommandId::Copy, info.has_selection),
        (CommandId::Paste, info.clipboard_has_text && !info.read_only),
        (CommandId::Delete, info.has_selection && !info.read_only),
        (CommandId::SelectAll, !info.empty && !info.all_selected),
    ] {
        let mut spec = crate::shell::commands::spec_for(id);
        spec.enabled = enabled;
        items.push(spec.menu_item());
    }
    items
}

fn apply_side_visibility(ui: &mut Ui<Msg>, doc: &mut QuestDoc) {
    let visible = doc.side_pref.unwrap_or(doc.doc_width >= 1100);
    if doc.side.visible != visible {
        doc.side.visible = visible;
        side::set_visible(ui, &doc.side, visible);
        if visible {
            let width = doc.side.width;
            ui[doc.side.panel].set_bounds(0, 0, width, 200);
        }
    }
    if ui[doc.side_button].is_checked() != visible {
        ui[doc.side_button].set_checked(visible);
    }
}

/// Writes the quest back to the project and refreshes the document presentation.
fn after_source_changed(app: &mut App, ui: &mut Ui<Msg>, index: usize) {
    let (key, current, dialect, line_ending) = {
        let Some(quest) = app.documents[index].quest.as_ref() else {
            return;
        };
        (
            quest.key.clone(),
            quest.current.clone(),
            quest.dialect,
            quest.line_ending,
        )
    };
    let revision = write_project_source(app, &key, dialect, &current, line_ending);
    let project = app.open.as_ref().map(|open| open.project.clone());
    let bitmaps = app.bitmaps.clone();
    let env_still_alive = app.documents.get(index).is_some_and(|document| {
        document.quest.as_ref().is_some_and(|quest| {
            quest
                .data
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .project_arc()
                .is_some()
        })
    });
    let rebuilt = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        revision.map(|revision| {
            (
                revision,
                if env_still_alive {
                    None
                } else {
                    Some(Arc::new(env::QuestEnvData::new(
                        open.project.clone(),
                        app.ref_ui.service(),
                        bitmaps,
                    )))
                },
            )
        })
    };
    {
        let document = &mut app.documents[index];
        let Some(quest) = document.quest.as_mut() else {
            return;
        };
        if let Some((revision, rebuilt)) = rebuilt {
            if let Some(rebuilt) = rebuilt {
                *quest.data.lock().unwrap_or_else(|error| error.into_inner()) = rebuilt;
            }
            quest.snapshot_revision = revision;
        }
        refresh_presentation(ui, quest);
        quest.graph_stale = true;
        if quest.active_tab == 1 {
            rebuild_graph(ui, quest);
            quest.graph_stale = false;
        }
        if let Some(project) = project.as_deref() {
            sync_header(ui, quest, project);
        }
        document.dirty = is_dirty(quest);
        let panel = document.panel;
        let dirty = document.dirty;
        ui.set_dirty(panel, dirty);
        if let Some(project) = project.as_deref() {
            let title = crate::tooltips::quest_display_name(project, &quest.key);
            ui.set_panel_caption(panel, title);
        }
    }
    app.schedule_validation(
        ui,
        Some(RecordRef::new("quests".to_owned(), key.clone())),
        false,
    );
    app.refresh_commands(ui);
    app.refresh_window_menu(ui);
    app.sync_caption(ui);
    app.note_quest_source_edit(key);
}

fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Whether a text change continues the previous single-character typing or deletion.
fn can_coalesce_edit(quest: &QuestDoc, old: &str, new: &str) -> Option<LastEdit> {
    let last = quest.last_edit?;
    if quest.undo.is_empty() {
        return None;
    }
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let mut prefix = 0;
    while prefix < old_chars.len()
        && prefix < new_chars.len()
        && old_chars[prefix] == new_chars[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_chars.len().saturating_sub(prefix)
        && suffix < new_chars.len().saturating_sub(prefix)
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed = old_chars
        .len()
        .saturating_sub(prefix)
        .saturating_sub(suffix);
    let inserted = new_chars
        .len()
        .saturating_sub(prefix)
        .saturating_sub(suffix);
    if inserted == 1 && removed == 0 {
        let ch = *new_chars.get(prefix)?;
        if last.kind == EditKind::Insert
            && last.end == prefix
            && word_char(last.ch)
            && (word_char(ch) || ch == ' ' || ch == '\t')
        {
            return Some(LastEdit {
                kind: EditKind::Insert,
                end: prefix + 1,
                ch,
            });
        }
        return None;
    }
    if inserted == 0 && removed == 1 {
        let ch = *old_chars.get(prefix)?;
        if last.kind == EditKind::Delete
            && (last.end == prefix || last.end == prefix + 1)
            && word_char(last.ch)
            && word_char(ch)
        {
            return Some(LastEdit {
                kind: EditKind::Delete,
                end: prefix,
                ch,
            });
        }
    }
    None
}

fn single_edit_kind(old: &str, new: &str) -> Option<LastEdit> {
    let old_chars: Vec<char> = old.chars().collect();
    let new_chars: Vec<char> = new.chars().collect();
    let mut prefix = 0;
    while prefix < old_chars.len()
        && prefix < new_chars.len()
        && old_chars[prefix] == new_chars[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_chars.len().saturating_sub(prefix)
        && suffix < new_chars.len().saturating_sub(prefix)
        && old_chars[old_chars.len() - 1 - suffix] == new_chars[new_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let removed = old_chars
        .len()
        .saturating_sub(prefix)
        .saturating_sub(suffix);
    let inserted = new_chars
        .len()
        .saturating_sub(prefix)
        .saturating_sub(suffix);
    if inserted == 1 && removed == 0 {
        let ch = *new_chars.get(prefix)?;
        Some(LastEdit {
            kind: EditKind::Insert,
            end: prefix + 1,
            ch,
        })
    } else if inserted == 0 && removed == 1 {
        let ch = *old_chars.get(prefix)?;
        Some(LastEdit {
            kind: EditKind::Delete,
            end: prefix,
            ch,
        })
    } else {
        None
    }
}

fn record_user_change(app: &mut App, ui: &mut Ui<Msg>, index: usize, text: String) {
    {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        if quest.current == text {
            return;
        }
        let old = quest.current.clone();
        let new_caret = ui[quest.memo].caret();
        let coalesce = can_coalesce_edit(quest, &old, &text);
        if let Some(last) = coalesce {
            quest.last_edit = Some(last);
        } else {
            push_undo(quest);
            quest.last_edit = single_edit_kind(&old, &text);
        }
        quest.current = text;
        quest.caret = new_caret;
    }
    after_source_changed(app, ui, index);
}

fn apply_programmatic_change(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    new_text: String,
    caret_byte: Option<usize>,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let changed = {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        if quest.current == new_text {
            false
        } else {
            push_undo(quest);
            replace_source(ui, quest, &new_text, caret_byte);
            quest.last_edit = None;
            if caret_byte.is_some() {
                let memo = quest.memo;
                let caret = ui[memo].caret();
                ui[memo].reveal_index(caret, 3);
            }
            true
        }
    };
    if !changed {
        return;
    }
    after_source_changed(app, ui, index);
}

/// Applies a dialect translation as one undoable document edit.
pub(crate) fn apply_translation(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &Key,
    new_text: String,
    new_dialect: Dialect,
) {
    let doc = DocKey::Quest(key.clone());
    let index = match doc_index(app, &doc) {
        Some(index) => index,
        None => {
            app.open_document(doc.clone(), ui);
            let Some(index) = doc_index(app, &doc) else {
                return;
            };
            index
        }
    };
    let changed = {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        if quest.current == new_text && quest.dialect == new_dialect {
            false
        } else {
            push_undo(quest);
            quest.dialect = new_dialect;
            let new_text = LineEnding::normalize(&new_text);
            replace_source(ui, quest, &new_text, None);
            quest.last_edit = None;
            true
        }
    };
    if changed {
        after_source_changed(app, ui, index);
    }
}

/// Applies document undo/redo for a quest editor tab.
pub fn undo_redo(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, undo: bool) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    let target = if undo {
        let Some(previous) = quest.undo.pop() else {
            status::set_message(ui, app.status, "Nothing to undo");
            return;
        };
        quest.redo.push(QuestSnapshot {
            text: quest.current.clone(),
            dialect: quest.dialect,
            caret: Some(quest.caret),
        });
        previous
    } else {
        let Some(next) = quest.redo.pop() else {
            status::set_message(ui, app.status, "Nothing to redo");
            return;
        };
        quest.undo.push(QuestSnapshot {
            text: quest.current.clone(),
            dialect: quest.dialect,
            caret: Some(quest.caret),
        });
        next
    };
    restore_snapshot(ui, quest, &target);
    after_source_changed(app, ui, index);
    status::set_message(
        ui,
        app.status,
        if undo {
            "Undid: Quest edit"
        } else {
            "Redid: Quest edit"
        },
    );
}

/// Label for the Edit menu / toolbar undo buttons.
pub fn undo_label(doc: &QuestDoc, undo: bool) -> Option<&'static str> {
    if undo {
        (!doc.undo.is_empty()).then_some("Quest edit")
    } else {
        (!doc.redo.is_empty()).then_some("Quest edit")
    }
}

/// Discards unsaved edits on one quest document because its source was
/// reloaded from disk. Leaves `snapshot_revision` stale so the normal project
/// refresh updates completion environment, graph and header.
pub(crate) fn reset_for_reload(
    ui: &mut Ui<Msg>,
    quest: &mut QuestDoc,
    project: &Project,
    key: &Key,
) {
    let Some(source) = project.quests.get(key) else {
        return;
    };
    let dialect = env::dialect_of(source);
    quest.line_ending = LineEnding::detect(&source.text);
    let text = LineEnding::normalize(&source.text);
    quest.current = text.clone();
    quest.saved = text.clone();
    quest.saved_dialect = dialect;
    quest.dialect = dialect;
    quest.undo.clear();
    quest.redo.clear();
    quest.last_edit = None;
    quest.graph_stale = true;
    ui[quest.memo].set_text(text);
    quest.caret = 0;
}

/// Resets every open quest document to the current project source and
/// discards undo history (used after reloading the project from disk).
pub(crate) fn reset_all_to_project(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let project = open.project.clone();
    let revision = project.revision();
    let rebuilt = Arc::new(env::QuestEnvData::new(
        project.clone(),
        app.ref_ui.service(),
        app.bitmaps.clone(),
    ));
    let mut remove = Vec::new();
    for index in 0..app.documents.len() {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            continue;
        };
        let key = quest.key.clone();
        let Some(source) = project.quests.get(&key) else {
            remove.push(index);
            continue;
        };
        let dialect = env::dialect_of(source);
        quest.undo.clear();
        quest.redo.clear();
        quest.line_ending = LineEnding::detect(&source.text);
        let snapshot = QuestSnapshot {
            text: LineEnding::normalize(&source.text),
            dialect,
            caret: None,
        };
        restore_snapshot(ui, quest, &snapshot);
        quest.saved = snapshot.text.clone();
        quest.saved_dialect = dialect;
        *quest.data.lock().unwrap_or_else(|error| error.into_inner()) = rebuilt.clone();
        quest.snapshot_revision = revision;
        refresh_presentation(ui, quest);
        quest.graph_stale = true;
        if quest.active_tab == 1 {
            rebuild_graph(ui, quest);
            quest.graph_stale = false;
        }
        sync_header(ui, quest, &project);
        app.documents[index].undo = UndoStack::new();
        app.documents[index].save_point = app.documents[index].undo.save_point();
        app.documents[index].save_cursor = 0;
        app.documents[index].dirty = false;
        let panel = app.documents[index].panel;
        ui.set_dirty(panel, false);
    }
    for index in remove.into_iter().rev() {
        let document = app.documents.remove(index);
        ui.remove_panel(document.panel);
    }
}

/// Reverts a quest document to its last saved source (close "No").
pub fn revert_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        quest.undo.clear();
        quest.redo.clear();
        let saved = QuestSnapshot {
            text: quest.saved.clone(),
            dialect: quest.saved_dialect,
            caret: None,
        };
        restore_snapshot(ui, quest, &saved);
    }
    after_source_changed(app, ui, index);
}

/// Refreshes open quest documents when the project model changed (record names,
/// renamed keys, icons, catalog, metadata or externally rewritten quest sources).
pub fn refresh_project_data(app: &mut App, ui: &mut Ui<Msg>) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let revision = open.project.revision();
    let project = open.project.clone();
    let any_stale = app.documents.iter().any(|document| {
        document
            .quest
            .as_ref()
            .is_some_and(|quest| quest.snapshot_revision != revision)
    });
    if !any_stale {
        return;
    }
    let rebuilt = Arc::new(env::QuestEnvData::new(
        project.clone(),
        app.ref_ui.service(),
        app.bitmaps.clone(),
    ));
    for index in 0..app.documents.len() {
        let needs = app.documents[index]
            .quest
            .as_ref()
            .is_some_and(|quest| quest.snapshot_revision != revision);
        if !needs {
            continue;
        }
        let source = app.documents[index]
            .quest
            .as_ref()
            .and_then(|quest| project.quests.get(&quest.key))
            .map(|source| {
                (
                    LineEnding::normalize(&source.text),
                    env::dialect_of(source),
                    LineEnding::detect(&source.text),
                )
            });
        let document = &mut app.documents[index];
        let Some(quest) = document.quest.as_mut() else {
            continue;
        };
        let mut source_changed = false;
        if let Some((source_text, source_dialect, line_ending)) = source {
            let was_clean = !is_dirty(quest);
            if source_text != quest.current || source_dialect != quest.dialect {
                quest.dialect = source_dialect;
                quest.line_ending = line_ending;
                if source_text != quest.current {
                    replace_source(ui, quest, &source_text, None);
                }
                source_changed = true;
                if was_clean {
                    quest.saved = source_text;
                    quest.saved_dialect = source_dialect;
                }
            }
        }
        *quest.data.lock().unwrap_or_else(|error| error.into_inner()) = rebuilt.clone();
        quest.snapshot_revision = revision;
        refresh_presentation(ui, quest);
        if source_changed {
            quest.graph_stale = true;
            if quest.active_tab == 1 {
                rebuild_graph(ui, quest);
                quest.graph_stale = false;
            }
        }
        sync_header(ui, quest, &project);
        document.dirty = is_dirty(quest);
        let panel = document.panel;
        let dirty = document.dirty;
        ui.set_dirty(panel, dirty);
    }
}

/// Applies a decoded record thumbnail to quest completion icons and reference chips.
pub fn apply_thumb_ready(app: &mut App, ui: &mut Ui<Msg>, ready: &eostudio::thumbs::ThumbReady) {
    let Some(image) = app
        .ref_ui
        .service()
        .and_then(|service| service.get(&ready.0))
    else {
        return;
    };
    for document in &mut app.documents {
        let Some(quest) = document.quest.as_mut() else {
            continue;
        };
        let mut guard = quest.data.lock().unwrap_or_else(|error| error.into_inner());
        let changed = Arc::make_mut(&mut guard).apply_thumb(&ready.0, image.clone());
        let snapshot = if changed { Some(guard.clone()) } else { None };
        drop(guard);
        if let Some(snapshot) = snapshot
            && let Some(env) = snapshot.env()
        {
            let occurrences = refs::occurrences(&quest.analysis, &env);
            let colors = AppColors::from_scheme(ui.scheme());
            let (chips, chip_refs) = highlight::chips(&quest.analysis, &env, &occurrences, &colors);
            quest.chip_refs = chip_refs;
            *quest
                .chip_meta
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = quest.chip_refs.clone();
            ui[quest.memo].set_chips(chips);
            side::sync(
                ui,
                &mut quest.side,
                quest.dialect,
                &quest.analysis,
                &env,
                &occurrences,
            );
        }
    }
}

fn jump_to_span(ui: &mut Ui<Msg>, doc: &QuestDoc, start: usize, end: usize) {
    let start_char = char_index_for_byte(&doc.current, start);
    let end_char = char_index_for_byte(&doc.current, end);
    ui[doc.memo].set_selection(start_char, end_char.max(start_char));
    ui[doc.memo].reveal_index(start_char, 3);
    ui.focus(doc.memo);
}

fn goto_state_at_caret(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let offset = ui[quest.memo].caret_byte();
    goto_state_at_offset(app, ui, key, offset, false, true);
}

/// F12 at the caret and Ctrl+click in the text share this: record references open their
/// record, a state definition opens its references, and a state reference jumps to its
/// definition with the previous place on the Back/Forward history.
fn goto_state_at_offset(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    offset: usize,
    from_click: bool,
    definition_opens_references: bool,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let snapshot = quest.snapshot();
    if let Some(env) = snapshot.env()
        && let Some(occurrence) = refs::occurrence_at(&quest.analysis, &env, offset)
    {
        let kind = occurrence.kind;
        let target = occurrence.key.clone();
        open_reference(app, ui, key, kind, &target);
        return;
    }
    let parsed = quest.analysis.parsed.clone();
    let dialect = quest.dialect;
    let state_occurrence = state_at(&parsed, offset);
    if let Some(occurrence) = &state_occurrence
        && occurrence.kind == StateOccurrenceKind::Definition
        && definition_opens_references
    {
        open_reference_list_at(app, ui, key, offset);
        return;
    }
    let location = goto_state(&parsed, offset);
    let Some(location) = location else {
        if let Some(occurrence) = state_occurrence
            && parsed.ast.state(dialect, &occurrence.state).is_none()
            && !occurrence.state.is_empty()
        {
            status::set_message(
                ui,
                app.status,
                format!("There is no state '{}'", occurrence.state),
            );
        } else {
            status::set_message(
                ui,
                app.status,
                "Place the caret on a state name or reference",
            );
        }
        return;
    };
    let line = parsed.line_col(location.span.start).line;
    let target_char = char_index_for_byte(
        app.documents[index]
            .quest
            .as_ref()
            .map_or("", |quest| quest.current.as_str()),
        location.span.start,
    );
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let origin_span = state_occurrence
        .as_ref()
        .map_or(location.span, |occurrence| occurrence.span);
    let origin_char = char_index_for_byte(&quest.current, origin_span.start);
    let memo = quest.memo;
    if from_click {
        ui.focus(memo);
        ui[memo].set_caret(origin_char);
    }
    let mut extra = crate::map_edit::history::HistoryEntry::for_doc(key.clone());
    extra.caret = Some(target_char);
    crate::map_edit::history::record_navigation(app, ui, key.clone(), Some(extra));
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    jump_to_span(ui, quest, location.span.start, location.span.end);
    status::set_message(
        ui,
        app.status,
        format!("State '{}' (line {line})", location.name),
    );
}

fn occurrence_kind(kind: StateOccurrenceKind) -> &'static str {
    match kind {
        StateOccurrenceKind::Definition => "definition",
        StateOccurrenceKind::Goto => "goto",
        StateOccurrenceKind::SetState => "SetState",
    }
}

fn open_reference_list(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let offset = ui[quest.memo].caret_byte();
    open_reference_list_at(app, ui, key, offset);
}

fn open_reference_list_at(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, offset: usize) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let Some(occurrence) = state_at(&quest.analysis.parsed, offset) else {
        status::set_message(ui, app.status, "Place the caret on a state name");
        return;
    };
    let state_name = occurrence.state;
    let occurrences = find_references(&quest.analysis.parsed, &state_name);
    if occurrences.is_empty() {
        status::set_message(
            ui,
            app.status,
            format!("No references to state '{state_name}'"),
        );
        return;
    }
    let doc = key.clone();
    let width = 480;
    let height = 280;
    let mut form = ui
        .form()
        .caption(format!("References to state '{state_name}'"))
        .client_size(width, height)
        .border(bevel::BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result({
            let doc = doc.clone();
            move |result| {
                Msg::Quest(QuestMsg::ReferenceResult {
                    doc: doc.clone(),
                    result,
                })
            }
        });
    let form_id = form.id();
    let count = occurrences.len();
    form.add(
        Label::new(format!(
            "{count} occurrence{} of '{state_name}' \u{2014} activate one to jump to it",
            if count == 1 { "" } else { "s" }
        ))
        .show_accel_char(false)
        .bounds(12, 10, width - 24, 16),
    );
    let rows: Vec<(String, String)> = occurrences
        .iter()
        .map(|occurrence| {
            let line = quest.analysis.parsed.line_col(occurrence.span.start).line;
            let owner = if occurrence.owner.is_empty() {
                String::new()
            } else {
                format!("in state {}", occurrence.owner)
            };
            let position = format!("line {line}");
            let detail = match occurrence.kind {
                StateOccurrenceKind::Definition => position.clone(),
                _ => format!("{} {position}", occurrence_kind(occurrence.kind)),
            };
            let caption = if occurrence.owner.is_empty() {
                format!("{} \u{2014} {}", occurrence.state, detail)
            } else {
                format!("{} \u{2014} {} {owner}", occurrence.state, detail)
            };
            (
                caption,
                if owner.is_empty() {
                    detail
                } else {
                    format!("{owner} \u{00b7} {position}")
                },
            )
        })
        .collect();
    let list = form.add(
        ListView::new()
            .with_style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .bounds(12, 34, width - 24, height - 84)
            .column(Column::new("Occurrence").with_width(300))
            .column(Column::new("Where").with_width(150))
            .virtual_rows(rows.len(), {
                let rows = rows.clone();
                move |row| {
                    rows.get(row).map_or_else(
                        || ListItem::new(""),
                        |(caption, detail)| ListItem::new(caption.clone()).subitem(detail.clone()),
                    )
                }
            })
            .on_activate({
                let doc = doc.clone();
                move |row| {
                    Msg::Quest(QuestMsg::ReferenceActivate {
                        doc: doc.clone(),
                        row,
                    })
                }
            }),
    );
    let close = form.add(
        Button::new("Close")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 35, 78, 23),
    );
    let _ = close;
    ui.focus(list);
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    quest.reference_list = Some(QuestReferenceList {
        form: form_id,
        state: state_name,
        occurrences,
    });
}

fn update_rename_dialog(
    ui: &mut Ui<Msg>,
    dialog: &QuestRenameDialog,
    source: &str,
    dialect: Dialect,
) -> Result<Vec<TextEdit>, String> {
    if dialog.text == dialog.old_name {
        ui[dialog.validation].set_caption("Enter a new state name.");
        ui[dialog.ok].set_enabled(false);
        return Err("unchanged".to_owned());
    }
    let parsed = parse(source, dialect);
    match rename_state(&parsed, &dialog.old_name, &dialog.text) {
        Ok(edits) => {
            let count = edits.len();
            ui[dialog.validation].set_caption(format!(
                "{count} occurrence{} will be renamed.",
                if count == 1 { "" } else { "s" }
            ));
            ui[dialog.ok].set_enabled(true);
            Ok(edits)
        }
        Err(error) => {
            ui[dialog.validation].set_caption(error.to_string());
            ui[dialog.ok].set_enabled(false);
            Err(error.to_string())
        }
    }
}

fn open_rename_dialog(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, offset: Option<usize>) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let offset = offset.unwrap_or_else(|| ui[quest.memo].caret_byte());
    let Some(occurrence) = state_at(&quest.analysis.parsed, offset) else {
        status::set_message(ui, app.status, "Place the caret on a state name");
        return;
    };
    let old_name = occurrence.state;
    let dialect = quest.dialect;
    let source = quest.current.clone();
    let doc = key.clone();
    let width = 420;
    let height = 170;
    let mut form = ui
        .form()
        .caption(format!("Rename State '{old_name}'"))
        .client_size(width, height)
        .border(bevel::BorderStyle::Dialog)
        .modal(app.form)
        .centered()
        .on_result({
            let doc = doc.clone();
            move |result| {
                Msg::Quest(QuestMsg::RenameResult {
                    doc: doc.clone(),
                    result,
                })
            }
        });
    form.add(
        Label::new(format!("Rename state '{old_name}' to:"))
            .show_accel_char(false)
            .bounds(12, 12, width - 24, 16),
    );
    let edit = form.add(
        Edit::new(old_name.as_str())
            .max_length(64)
            .bounds(12, 34, width - 24, 21)
            .on_change({
                let doc = doc.clone();
                move |text| {
                    Msg::Quest(QuestMsg::RenameText {
                        doc: doc.clone(),
                        text,
                    })
                }
            }),
    );
    let validation = form.add(
        Label::new("Enter a new state name.")
            .show_accel_char(false)
            .bounds(12, 64, width - 24, 30),
    );
    let ok = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(width - 12 - 78 - 8 - 78, height - 35, 78, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 35, 78, 23),
    );
    ui.focus(edit);
    ui[edit].select_all();
    let dialog = QuestRenameDialog {
        validation,
        ok,
        old_name: old_name.clone(),
        text: old_name,
    };
    let _ = update_rename_dialog(ui, &dialog, &source, dialect);
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    quest.rename = Some(dialog);
}

fn apply_rename_dialog(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(dialog) = app.documents[index]
        .quest
        .as_mut()
        .and_then(|q| q.rename.take())
    else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let old_name = dialog.old_name.clone();
    let new_name = dialog.text.clone();
    let parsed = parse(&quest.current, quest.dialect);
    let edits = match rename_state(&parsed, &old_name, &new_name) {
        Ok(edits) if !edits.is_empty() => edits,
        Ok(_) => return,
        Err(error) => {
            status::set_message(ui, app.status, format!("Rename failed: {error}"));
            return;
        }
    };
    let new_text = TextEdit::apply_all(&quest.current, &edits);
    let caret = edits
        .first()
        .map(|edit| edit.span.start.saturating_add(new_name.len()))
        .unwrap_or(0);
    apply_programmatic_change(app, ui, key, new_text, Some(caret));
    status::set_message(
        ui,
        app.status,
        format!("Renamed state '{old_name}' to '{new_name}'"),
    );
}

fn pick_request_at(
    source: &str,
    analysis: &Analysis,
    snapshot: &QuestEnvView<'_>,
    offset: usize,
) -> Option<QuestPickRequest> {
    for state in &analysis.ast().states {
        for entry in &state.entries {
            for call in entry.calls() {
                if offset < call.span.start || offset > call.span.end.max(call.span.start) {
                    continue;
                }
                let Some(entry_catalog) = snapshot
                    .catalog()
                    .entry(CallKind::Action, &call.name)
                    .or_else(|| snapshot.catalog().entry(CallKind::Rule, &call.name))
                else {
                    continue;
                };
                let mut map_index = None;
                let mut x_index = None;
                let mut y_index = None;
                for (index, param) in entry_catalog.params.iter().enumerate() {
                    match param.ty {
                        ParamType::Map => map_index = Some(index),
                        ParamType::CoordX => x_index = Some(index),
                        ParamType::CoordY => y_index = Some(index),
                        _ => {}
                    }
                }
                let (Some(x_index), Some(y_index)) = (x_index, y_index) else {
                    continue;
                };
                let args = call
                    .args
                    .iter()
                    .map(|arg| (arg.span.start, arg.span.end))
                    .collect::<Vec<_>>();
                return Some(QuestPickRequest {
                    call_start: call.span.start,
                    call_end: call.span.end.max(call.span.start),
                    name_end: call.name_span.end,
                    args,
                    map_index,
                    x_index,
                    y_index,
                    arg_count: entry_catalog.params.len(),
                });
            }
        }
    }
    let _ = source;
    None
}

fn pick_initial_values(
    source: &str,
    analysis: &Analysis,
    snapshot: &QuestEnvView<'_>,
    request: &QuestPickRequest,
    project: &Project,
) -> (Option<Key>, i32, i32) {
    let mut map_key = None;
    let mut x = 0;
    let mut y = 0;
    // Recover the call's argument values through the AST.
    for state in &analysis.ast().states {
        for entry in &state.entries {
            for call in entry.calls() {
                if call.span.start != request.call_start {
                    continue;
                }
                if let Some(index) = request.map_index
                    && let Some(arg) = call.args.get(index)
                    && let Some(reference) = match &arg.value {
                        eostudio_quest::ArgValue::Ref(reference) => Some(reference.clone()),
                        _ => None,
                    }
                {
                    map_key = Key::new(reference.key.clone()).ok();
                } else if let Some(index) = request.map_index
                    && let Some(arg) = call.args.get(index)
                    && let Some(id) = arg.value.as_int()
                    && let Ok(id) = u32::try_from(id)
                {
                    map_key = project
                        .lock
                        .table("maps")
                        .and_then(|lock| lock.key_of(id))
                        .cloned();
                }
                if let Some(arg) = call.args.get(request.x_index)
                    && let Some(value) = arg.value.as_int()
                {
                    x = value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                }
                if let Some(arg) = call.args.get(request.y_index)
                    && let Some(value) = arg.value.as_int()
                {
                    y = value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                }
            }
        }
    }
    let _ = (source, snapshot);
    (map_key, x, y)
}

fn open_quest_coord_picker(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    if app.coord_picker.is_some() {
        status::set_message(ui, app.status, "The coordinate picker is already open");
        return;
    }
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let offset = ui[quest.memo].caret_byte();
    let snapshot = quest.snapshot();
    let Some(env) = snapshot.env() else {
        return;
    };
    let Some(request) = pick_request_at(&quest.current, &quest.analysis, &env, offset) else {
        status::set_message(
            ui,
            app.status,
            "Place the caret inside a coordinate argument first",
        );
        return;
    };
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let Some(source) = app.bitmaps.as_ref() else {
        return;
    };
    let (map_key, x, y) = pick_initial_values(
        &quest.current,
        &quest.analysis,
        &env,
        &request,
        &open.project,
    );
    let picker = crate::editor::coord_picker::open_quest(
        ui,
        app.form,
        &open.project,
        source,
        app.ref_ui.service(),
        key.clone(),
        map_key,
        x,
        y,
    );
    match picker {
        Some(picker) => {
            if let Some(quest) = app.documents[index].quest.as_mut() {
                quest.pending_pick = Some(request);
            }
            app.coord_picker = Some(picker);
        }
        None => status::set_message(ui, app.status, "No maps are available"),
    }
}

/// Finishes the M5 coordinate picker for a quest call, inserting map/X/Y text.
pub fn finish_coord_picker(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    map_key: &Key,
    tile: (i32, i32),
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    let Some(request) = quest.pending_pick.take() else {
        return;
    };
    let source = quest.current.clone();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut param_values: Vec<(usize, String)> = Vec::new();
    if let Some(map_index) = request.map_index {
        param_values.push((map_index, format!("@map:{}", map_key.as_str())));
    }
    param_values.push((request.x_index, tile.0.to_string()));
    param_values.push((request.y_index, tile.1.to_string()));
    param_values.sort_by_key(|(index, _)| *index);
    let mut missing: Vec<(usize, String)> = Vec::new();
    for (index, value) in param_values {
        if index >= request.arg_count && index >= request.args.len() {
            missing.push((index, value));
            continue;
        }
        if let Some((start, end)) = request.args.get(index) {
            edits.push((*start, *end, value));
        } else {
            missing.push((index, value));
        }
    }
    if !missing.is_empty() {
        missing.sort_by_key(|(index, _)| *index);
        let joined = missing
            .into_iter()
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
            .join(", ");
        let call_end = request.call_end.min(source.len());
        let search_start = request.name_end.min(call_end);
        let open_paren = source
            .get(search_start..call_end)
            .and_then(|slice| slice.find('(').map(|at| search_start + at));
        if request.args.is_empty() {
            let position = open_paren.map_or(search_start, |at| at + 1);
            edits.push((position, position, joined));
        } else {
            let close = source
                .get(search_start..call_end)
                .and_then(|slice| slice.rfind(')').map(|at| search_start + at))
                .unwrap_or(call_end);
            let before = source[..close].trim_end();
            let needs_comma = !before.ends_with(',') && !before.ends_with('(');
            let insertion = if needs_comma {
                format!(", {joined}")
            } else {
                format!(" {joined}")
            };
            edits.push((close, close, insertion));
        }
    }
    edits.sort_by_key(|(start, end, _)| (*start, *end));
    let mut new_text = source.clone();
    let mut caret = edits
        .last()
        .map_or(0, |(start, _, value)| start + value.len());
    for (start, end, value) in edits.into_iter().rev() {
        let start = start.min(new_text.len());
        let end = end.min(new_text.len()).max(start);
        new_text.replace_range(start..end, &value);
        if start <= caret {
            caret = caret
                .saturating_add(value.len())
                .saturating_sub(end - start);
        }
    }
    apply_programmatic_change(app, ui, key, new_text, Some(caret));
    let map_name = app
        .open
        .as_ref()
        .map(|open| crate::display::map_name(&open.project, map_key))
        .unwrap_or_else(|| map_key.as_str().to_owned());
    status::set_message(
        ui,
        app.status,
        format!("Picked tile ({}, {}) on {map_name}", tile.0, tile.1),
    );
}

fn handle_completion_accepted(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, text: &str) {
    if text == PICK_ON_MAP_LABEL {
        open_quest_coord_picker(app, ui, key);
    }
}

fn handle_reference_activate(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, row: usize) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    let Some(list) = quest.reference_list.take() else {
        return;
    };
    ui.close(list.form);
    let Some(occurrence) = list.occurrences.get(row).cloned() else {
        return;
    };
    jump_to_span(ui, quest, occurrence.span.start, occurrence.span.end);
    status::set_message(
        ui,
        app.status,
        format!(
            "{} of state '{}' at line {}",
            occurrence_kind(occurrence.kind),
            list.state,
            quest.analysis.parsed.line_col(occurrence.span.start).line
        ),
    );
}

fn line_start_byte(text: &str, line: u32) -> usize {
    let target = line.max(1) as usize;
    if target == 1 {
        return 0;
    }
    let mut current = 1usize;
    for (index, ch) in text.char_indices() {
        if ch == '\n' {
            current += 1;
            if current == target {
                return index + 1;
            }
        }
    }
    text.len()
}

/// Opens the translation loss report for `key`, opening its editor tab first
/// so loss line links have a source to jump to.
pub(crate) fn open_translation_report(app: &mut App, ui: &mut Ui<Msg>, key: &Key) {
    let doc = DocKey::Quest(key.clone());
    if doc_index(app, &doc).is_none() {
        app.open_document(doc.clone(), ui);
    }
    if let Some(old) = app.quest_translate_dialog.take() {
        ui.close(old.form);
    }
    match translate::request_translation(app, ui, key) {
        Some(dialog) => {
            app.quest_translate_dialog = Some(dialog);
        }
        None => {
            status::set_message(ui, app.status, "Quest not found".to_owned());
        }
    }
}

fn update_quest_meta_field(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, title: String) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let quest_key = quest.key.clone();
    let source_name = source_quest_name(quest);
    let built = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        let old = open.project.quest_meta.get(&quest_key).cloned();
        let mut meta = old.clone().unwrap_or_default();
        // An empty title, or one equal to the source questname, means "no
        // override": the header already shows the source name.
        let trimmed = title.trim();
        if trimmed.is_empty() || source_name.as_deref() == Some(trimmed) {
            meta.title.clear();
        } else {
            meta.title = title;
        }
        let new = (!meta.is_empty()).then_some(meta);
        if new == old {
            return;
        }
        eostudio_core::edit::set_quest_meta_command(&open.project, &quest_key, new)
            .map_err(|error| error.to_string())
    };
    match built {
        Ok(command) => {
            if let Err(error) = app.apply_quest_meta_command(ui, &quest_key, command, true) {
                status::set_message(ui, app.status, format!("Metadata edit failed: {error}"));
            } else if let Some(project) = app.open.as_ref().map(|open| open.project.clone()) {
                let title = crate::tooltips::quest_display_name(&project, &quest_key);
                if let Some(index) = doc_index(app, key) {
                    let panel = app.documents[index].panel;
                    ui.set_panel_caption(panel, title);
                    let revision = project.revision();
                    if let Some(quest) = app.documents[index].quest.as_mut() {
                        sync_header(ui, quest, &project);
                        // A metadata title edit does not change the quest source,
                        // so the quest environment and chips stay valid.
                        quest.snapshot_revision = revision;
                    }
                }
                app.refresh_window_menu(ui);
                app.note_quest_meta_edit(quest_key.clone());
            }
        }
        Err(error) => {
            status::set_message(ui, app.status, format!("Metadata edit failed: {error}"));
        }
    }
}

fn handle_graph_resize(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, width: i32, height: i32) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    quest.graph_size = (width.max(1), height.max(1));
    if width > 0 && height > 0 {
        quest.graph.layout_for_canvas(width, height);
        if !quest.graph_user_interacted {
            let (pan, zoom) = graph::initial_view(&quest.graph, width, height);
            quest.graph_pan = pan;
            quest.graph_zoom = zoom;
            quest.graph_fitted = true;
        } else {
            clamp_graph_pan(quest);
        }
    }
    redraw_graph(ui, quest);
}

fn handle_graph_mouse(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: bevel::MouseEvent) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    match event.kind {
        MouseKind::Down(MouseButton::Left) => {
            let link_action = {
                let Some(quest) = app.documents[index].quest.as_ref() else {
                    return;
                };
                quest
                    .graph_links
                    .iter()
                    .find(|link| link.rect.contains(event.position))
                    .cloned()
                    .map(|link| {
                        let chip = quest
                            .chip_refs
                            .iter()
                            .find(|chip| chip.kind == link.kind && chip.key == link.key)
                            .cloned();
                        (link, chip)
                    })
            };
            if let Some((link, chip)) = link_action {
                let anchor = {
                    let Some(quest) = app.documents[index].quest.as_ref() else {
                        return;
                    };
                    let rect = ui
                        .widget_rect(quest.graph_canvas)
                        .unwrap_or_else(|| Rect::new(100, 100, 1, 1));
                    let offset = client_offset(ui, app.form);
                    Rect::new(
                        rect.x + offset.x + event.position.x,
                        rect.y + offset.y + event.position.y + 12,
                        1,
                        1,
                    )
                };
                if let Some(quest) = app.documents[index].quest.as_ref() {
                    ui.focus(quest.graph_canvas);
                }
                if event.clicks >= 2 && event.modifiers.command() {
                    open_reference(app, ui, key, link.kind, &link.key);
                } else if event.clicks >= 2 {
                    if let Some(chip) = chip {
                        pick::open_change(
                            app,
                            ui,
                            key,
                            chip.span.start,
                            chip.span.end,
                            chip.kind,
                            chip.param,
                            Some(&chip.key),
                            anchor,
                        );
                    } else {
                        open_reference(app, ui, key, link.kind, &link.key);
                    }
                } else if event.modifiers.command() {
                    open_reference(app, ui, key, link.kind, &link.key);
                }
                return;
            }
            let Some(quest) = app.documents[index].quest.as_mut() else {
                return;
            };
            let (wx, wy) = graph::world_at(quest.graph_pan, quest.graph_zoom, event.position);
            let pressed = quest.graph.node_at(wx, wy);
            ui.focus(quest.graph_canvas);
            quest.graph_drag = Some(GraphDrag {
                start: event.position,
                pan: quest.graph_pan,
                pressed,
                moved: false,
            });
        }
        MouseKind::Move => {
            let mut status_hint = None;
            {
                let Some(quest) = app.documents[index].quest.as_mut() else {
                    return;
                };
                let mut redraw = false;
                if event.buttons.left {
                    if let Some(drag) = quest.graph_drag.as_mut() {
                        let dx = event.position.x - drag.start.x;
                        let dy = event.position.y - drag.start.y;
                        if dx.abs() > 3 || dy.abs() > 3 {
                            drag.moved = true;
                        }
                        if drag.moved {
                            quest.graph_pan = (drag.pan.0 + dx as f32, drag.pan.1 + dy as f32);
                            clamp_graph_pan(quest);
                            quest.graph_user_interacted = true;
                            redraw = true;
                        }
                    }
                } else {
                    let (wx, wy) =
                        graph::world_at(quest.graph_pan, quest.graph_zoom, event.position);
                    let hover = quest.graph.node_at(wx, wy);
                    let hover_changed = quest.hover_state != hover;
                    if hover_changed {
                        quest.hover_state = hover;
                        redraw = true;
                    }
                    let edge =
                        quest
                            .graph
                            .edge_at(quest.graph_pan, quest.graph_zoom, event.position);
                    let edge_changed = quest.hover_edge != edge;
                    if edge_changed {
                        quest.hover_edge = edge;
                    }
                    if hover_changed || edge_changed {
                        let canvas = quest.graph_canvas;
                        let hint = if let Some(index) = edge
                            && let Some(edge) = quest.graph.edges.get(index)
                        {
                            // The raw rule/action source for the hovered edge.
                            edge.raw.clone()
                        } else if let Some(index) = hover
                            && let Some(node) = quest.graph.nodes.get(index)
                        {
                            if node.desc.trim().is_empty() {
                                node.state.clone()
                            } else {
                                format!("{}\n{}", node.state, node.desc)
                            }
                        } else {
                            String::new()
                        };
                        let line = if hint.is_empty() {
                            "Drag to pan \u{00b7} + and \u{2212} zoom \u{00b7} 0 fits the graph"
                                .to_owned()
                        } else {
                            crate::quest_doc::one_line_hint(&hint)
                        };
                        if ui[canvas].accessible_description() != Some(line.as_str()) {
                            ui[canvas].set_accessible_description(line.clone());
                        }
                        status_hint = Some(line);
                    }
                }
                let link_hint = quest
                    .graph_links
                    .iter()
                    .find(|link| link.rect.contains(event.position))
                    .and_then(|link| {
                        let snapshot = quest.snapshot();
                        let env = snapshot.env()?;
                        env.record_card(link.kind, &link.key)
                            .map(|card| card.lines().join(" \u{00b7} "))
                    });
                if link_hint.is_some() {
                    status_hint = link_hint;
                }
                if redraw {
                    redraw_graph(ui, quest);
                }
            }
            if let Some(hint) = status_hint {
                app.set_status_hint(ui, &hint);
            }
        }
        MouseKind::Leave => {
            let redrew = if let Some(quest) = app.documents[index].quest.as_mut()
                && (quest.hover_state.is_some() || quest.hover_edge.is_some())
            {
                quest.hover_state = None;
                quest.hover_edge = None;
                redraw_graph(ui, quest);
                true
            } else {
                false
            };
            if redrew {
                app.clear_status_hint(ui);
            }
        }
        MouseKind::Up(MouseButton::Left) => {
            let activated = {
                let Some(quest) = app.documents[index].quest.as_mut() else {
                    return;
                };
                let drag = quest.graph_drag.take();
                let activated = match drag {
                    Some(drag) if !drag.moved => drag.pressed.and_then(|node_index| {
                        let node = quest.graph.nodes.get(node_index).cloned()?;
                        quest.active_tab = 0;
                        let pages = quest.pages;
                        ui[pages].set_selected_index(0);
                        quest.selected_state = Some(node_index);
                        Some(node)
                    }),
                    _ => None,
                };
                redraw_graph(ui, quest);
                activated
            };
            if let Some(node) = activated
                && let Some(index) = doc_index(app, key)
            {
                if let Some(quest) = app.documents[index].quest.as_ref() {
                    jump_to_span(ui, quest, node.name_span.start, node.name_span.end);
                }
                status::set_message(
                    ui,
                    app.status,
                    format!("State '{}' at line {}", node.state, node.line),
                );
            }
        }
        MouseKind::Wheel(lines) => {
            let Some(quest) = app.documents[index].quest.as_mut() else {
                return;
            };
            let factor = 1.15_f32.powi(lines);
            let (pan, zoom) =
                graph::zoom_around(quest.graph_pan, quest.graph_zoom, event.position, factor);
            quest.graph_pan = pan;
            quest.graph_zoom = zoom;
            clamp_graph_pan(quest);
            quest.graph_user_interacted = true;
            redraw_graph(ui, quest);
        }
        MouseKind::WheelPixels { x: _, y, .. } => {
            let Some(quest) = app.documents[index].quest.as_mut() else {
                return;
            };
            let factor = (y as f32 / 200.0).exp();
            let (pan, zoom) =
                graph::zoom_around(quest.graph_pan, quest.graph_zoom, event.position, factor);
            quest.graph_pan = pan;
            quest.graph_zoom = zoom;
            clamp_graph_pan(quest);
            quest.graph_user_interacted = true;
            redraw_graph(ui, quest);
        }
        MouseKind::Zoom { delta, .. } => {
            let Some(quest) = app.documents[index].quest.as_mut() else {
                return;
            };
            let factor = (1.0 + delta as f32).max(0.1);
            let (pan, zoom) =
                graph::zoom_around(quest.graph_pan, quest.graph_zoom, event.position, factor);
            quest.graph_pan = pan;
            quest.graph_zoom = zoom;
            clamp_graph_pan(quest);
            quest.graph_user_interacted = true;
            redraw_graph(ui, quest);
        }
        _ => {}
    }
}

/// Translates a [`Ui::widget_rect`] (window-outer coordinates) by the offset that makes it
/// relative to `form`'s client area, which popup and picker anchors expect.
pub(crate) fn client_offset(ui: &Ui<Msg>, form: FormId) -> Point {
    let client = ui.form_client_origin(form).unwrap_or_default();
    let outer = ui
        .form_rect(form)
        .map(|rect| rect.origin())
        .unwrap_or_default();
    Point::new(outer.x - client.x, outer.y - client.y)
}

pub(crate) fn reference_anchor(ui: &Ui<Msg>, form: FormId, quest: &QuestDoc, byte: usize) -> Rect {
    pick::anchor_from_memo(ui, form, quest, byte)
}

fn record_table_kind(kind: eostudio_quest::RefKind) -> &'static str {
    env::table_for_kind(kind)
}

fn open_reference(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    kind: eostudio_quest::RefKind,
    target: &str,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    if let Some(quest) = app.documents[index].quest.as_ref() {
        ui.focus(quest.memo);
    }
    let table = record_table_kind(kind);
    let Ok(record_key) = Key::new(target) else {
        status::set_message(ui, app.status, "Reference target missing");
        return;
    };
    if table == "quests" && key.quest_key() == Some(&record_key) {
        status::set_message(ui, app.status, "This reference points at this quest");
        return;
    }
    app.open_record_ref(ui, table, &record_key);
}

impl DocKey {
    fn quest_key(&self) -> Option<&Key> {
        match self {
            DocKey::Quest(key) => Some(key),
            _ => None,
        }
    }
}

fn open_reference_persistent(
    app: &mut App,
    ui: &mut Ui<Msg>,
    kind: eostudio_quest::RefKind,
    target: &str,
) {
    let Ok(record_key) = Key::new(target) else {
        status::set_message(ui, app.status, "Reference target missing");
        return;
    };
    app.open_record_ref_persistent(ui, record_table_kind(kind), &record_key);
}

fn handle_chip_click(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, event: bevel::ChipEvent) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let Some(chip) = quest.chip_refs.get(event.index).cloned() else {
        return;
    };
    if event.ctrl && event.clicks == 1 {
        open_reference(app, ui, key, chip.kind, &chip.key);
    } else if event.arrow || event.clicks >= 2 {
        pick::open_change_chip(app, ui, key, event.index);
    }
}

fn change_at_caret(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let byte = ui[quest.memo].caret_byte();
    let chip = quest
        .chip_refs
        .iter()
        .find(|chip| chip.span.start <= byte && byte <= chip.span.end)
        .cloned();
    let Some(chip) = chip else {
        status::set_message(ui, app.status, "Place the caret on a reference");
        return;
    };
    let anchor = reference_anchor(ui, app.form, quest, chip.span.start);
    pick::open_change(
        app,
        ui,
        key,
        chip.span.start,
        chip.span.end,
        chip.kind,
        chip.param,
        Some(&chip.key),
        anchor,
    );
}

fn find_uses(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    kind: eostudio_quest::RefKind,
    target: &str,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let side_visible = {
        let Some(quest) = app.documents[index].quest.as_ref() else {
            return;
        };
        quest.side.visible
    };
    if !side_visible {
        if let Some(quest) = app.documents[index].quest.as_mut() {
            quest.side_pref = Some(true);
            quest.side.visible = true;
            side::set_visible(ui, &quest.side, true);
            let width = quest.side.width;
            ui[quest.side.panel].set_bounds(0, 0, width, 200);
            let button = quest.side_button;
            ui[button].set_checked(true);
        }
        ui.relayout(app.form);
    }
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    let node = quest.side.nodes.iter().find_map(|(node, info)| match info {
        side::UsedNode::Record {
            kind: k,
            key: k2,
            places,
            ..
        } if *k == kind && k2 == target => Some((*node, places.len())),
        _ => None,
    });
    let Some((node, count)) = node else {
        status::set_message(ui, app.status, "No uses of this record in this quest");
        return;
    };
    let tree = quest.side.used_tree;
    if let Some(parent) = ui[tree].parent(node) {
        ui[tree].expand(parent);
    }
    ui[tree].expand(node);
    ui[tree].set_selected(Some(node));
    ui.focus(tree);
    status::set_message(
        ui,
        app.status,
        format!(
            "{count} use{} in this quest",
            if count == 1 { "" } else { "s" }
        ),
    );
}

fn show_reference_in_tree(
    app: &mut App,
    ui: &mut Ui<Msg>,
    kind: eostudio_quest::RefKind,
    target: &str,
) {
    let table = record_table_kind(kind);
    let node_key = match table {
        "maps" => format!("map:{target}"),
        "quests" => format!("quest:{target}"),
        _ => format!("record:{table}:{target}"),
    };
    app.tree.select_node(ui, &mut app.project_tree, &node_key);
    ui.show_panel(app.project_panel);
    ui.activate_panel(app.project_panel);
    ui.focus_first_in(app.project_panel);
    app.refresh_commands(ui);
}

fn sync_side_width(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let measured = {
        let Some(quest) = app.documents[index].quest.as_ref() else {
            return;
        };
        if !quest.side.visible {
            return;
        }
        ui.widget_rect(quest.side.panel)
            .map(|rect| rect.width)
            .filter(|width| *width >= 120)
    };
    let Some(measured) = measured else {
        return;
    };
    let changed = {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        if measured != quest.side.width {
            quest.side.width = measured;
            side::refresh_layout(ui, &mut quest.side);
            true
        } else {
            false
        }
    };
    if !changed {
        return;
    }
    let Some(project_key) = app
        .open
        .as_ref()
        .map(|open| crate::settings::Settings::project_key(&open.path))
    else {
        return;
    };
    app.settings
        .quest_side_panels
        .entry(project_key)
        .or_default()
        .width = Some(measured);
    app.save_settings(ui);
}

fn handle_caret_moved(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, caret: usize) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    sync_side_width(app, ui, key);
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    quest.caret = caret;
    if let Some(last) = quest.last_edit
        && last.end != caret
    {
        quest.last_edit = None;
    }
    let byte = ui[quest.memo].byte_at_char(caret);
    let dialect = quest.dialect;
    let analysis = quest.analysis.clone();
    side::update_caret_state(ui, &mut quest.side, dialect, &analysis, byte);
}

fn handle_state_click(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, row: usize) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let Some(state_row) = quest.side.states.get(row).cloned() else {
        return;
    };
    jump_to_span(ui, quest, state_row.span.start, state_row.span.end);
    if let Some(quest) = app.documents[index].quest.as_mut() {
        let dialect = quest.dialect;
        if quest.side.current_state.as_deref() != Some(state_row.name.as_str()) {
            quest.side.current_state = Some(state_row.name.clone());
            let analysis = quest.analysis.clone();
            let _ = dialect;
            let _ = analysis;
        }
    }
    let line = app.documents[index]
        .quest
        .as_ref()
        .map(|quest| quest.analysis.parsed.line_col(state_row.span.start).line)
        .unwrap_or(1);
    status::set_message(
        ui,
        app.status,
        format!("State '{}' (line {line})", state_row.name),
    );
}

fn jump_to_place(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, span: eostudio_quest::Span) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let line = {
        let Some(quest) = app.documents[index].quest.as_ref() else {
            return;
        };
        let line = quest.analysis.parsed.line_col(span.start).line;
        jump_to_span(ui, quest, span.start, span.end);
        line
    };
    if let Some(quest) = app.documents[index].quest.as_mut() {
        quest.caret = ui[quest.memo].caret();
    }
    status::set_message(ui, app.status, format!("Line {line}"));
}

fn handle_used_click(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, node: bevel::NodeId) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let Some(info) = quest.side.nodes.get(&node) else {
        return;
    };
    if let Some((_, _, span)) = info.place() {
        jump_to_place(app, ui, key, span);
    }
}

fn handle_used_activate(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, node: bevel::NodeId) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(info) = app.documents[index]
        .quest
        .as_ref()
        .and_then(|quest| quest.side.nodes.get(&node))
        .cloned()
    else {
        return;
    };
    if let Some((kind, _, _)) = info.record() {
        let target = match &info {
            side::UsedNode::Record { key, .. } | side::UsedNode::Use { key, .. } => key.clone(),
            side::UsedNode::Group(_) => return,
        };
        open_reference_persistent(app, ui, kind, &target);
    }
}

fn handle_used_context(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    node: bevel::NodeId,
    point: Point,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(info) = app.documents[index]
        .quest
        .as_ref()
        .and_then(|quest| quest.side.nodes.get(&node))
        .cloned()
    else {
        return;
    };
    side::context_menu(ui, app.form, key, node, point, Some(&info));
}

fn handle_used_action(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    node: bevel::NodeId,
    action: crate::msg::UsedRefAction,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(info) = app.documents[index]
        .quest
        .as_ref()
        .and_then(|quest| quest.side.nodes.get(&node))
        .cloned()
    else {
        return;
    };
    let Some((kind, target, display)) = info.record() else {
        return;
    };
    match action {
        crate::msg::UsedRefAction::Open => {
            open_reference_persistent(app, ui, kind, &target);
        }
        crate::msg::UsedRefAction::ReplaceAll => {
            let Some(quest) = app.documents[index].quest.as_ref() else {
                return;
            };
            let tree = quest.side.used_tree;
            let offset = client_offset(ui, app.form);
            let anchor = ui
                .widget_rect(tree)
                .map_or(Rect::new(100, 100, 1, 1), |rect| {
                    Rect::new(rect.x + offset.x + 24, rect.y + offset.y + 24, 1, 1)
                });
            pick::open_replace_all(app, ui, key, kind, &target, anchor);
        }
        crate::msg::UsedRefAction::CopyName => {
            ui.set_clipboard_text(display.clone());
            status::set_message(ui, app.status, format!("Copied {display}"));
        }
    }
}

fn run_quick_fix(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    edits: Vec<eostudio_quest::TextEdit>,
) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let source = quest.current.clone();
    let updated = eostudio_quest::TextEdit::apply_all(&source, &edits);
    let caret = edits
        .iter()
        .find_map(|edit| {
            if !edit.span.is_empty() {
                return None;
            }
            let position = edit.new_text.find("state ")?;
            if !edit.new_text[..position]
                .chars()
                .all(|ch| ch.is_whitespace())
            {
                return None;
            }
            Some(
                edit.span
                    .start
                    .saturating_add(position)
                    .saturating_add("state ".len()),
            )
        })
        .or_else(|| {
            edits.first().map(|edit| {
                let delta = updated.len().saturating_sub(source.len());
                edit.span.start.saturating_add(delta).min(updated.len())
            })
        });
    apply_programmatic_change(app, ui, key, updated, caret);
}

fn choice_fix_anchor(app: &App, ui: &Ui<Msg>, key: &DocKey, start: usize) -> Rect {
    app.documents
        .iter()
        .find(|document| &document.key == key)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| reference_anchor(ui, app.form, quest, start))
        .unwrap_or(Rect::new(100, 100, 1, 1))
}

fn choose_at(
    app: &mut App,
    ui: &mut Ui<Msg>,
    key: &DocKey,
    span_start: usize,
    span_end: usize,
    param: eostudio_quest::ParamType,
) {
    let anchor = choice_fix_anchor(app, ui, key, span_start);
    pick::open_choose_at(app, ui, key, span_start, span_end, param, anchor);
}

fn quick_fix_at_caret(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let byte = ui[quest.memo].caret_byte();
    let fixes: Vec<issues::QuestFix> = issues::issues_at(&quest.issues, byte)
        .into_iter()
        .filter_map(|index| quest.issues.get(index))
        .flat_map(|issue| issue.fixes.iter().cloned())
        .collect();
    if fixes.is_empty() {
        status::set_message(ui, app.status, "No quick fixes here");
        return;
    }
    if fixes.len() == 1 {
        apply_fix(app, ui, key, fixes.into_iter().next().expect("one fix"));
        return;
    }
    // Show the fixes directly under the caret's line (flipping above when there is no room).
    let char_index = ui[quest.memo].caret();
    let widget = ui
        .widget_rect(quest.memo)
        .unwrap_or_else(|| Rect::new(100, 100, 1, 1));
    let offset = client_offset(ui, app.form);
    let caret = ui[quest.memo]
        .caret_rect_at(char_index)
        .unwrap_or_else(|| Rect::new(0, 0, 1, 16));
    let anchor = Rect::new(
        widget.x + offset.x + caret.x,
        widget.y + offset.y + caret.y,
        1,
        caret.height,
    );
    let mut menu = bevel::Menu::new();
    let doc = key.clone();
    for fix in fixes {
        let message = if let Some(choose) = fix.choose {
            Msg::Quest(QuestMsg::ChooseAt {
                doc: doc.clone(),
                span_start: choose.span_start,
                span_end: choose.span_end,
                param: choose.param,
            })
        } else {
            Msg::Quest(QuestMsg::RunQuickFix {
                doc: doc.clone(),
                edits: fix.edits,
            })
        };
        menu = menu.item(bevel::MenuItem::new(fix.title).on_click(message));
    }
    ui.popup_menu_below(app.form, menu, anchor);
}

fn apply_fix(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, fix: issues::QuestFix) {
    if let Some(choose) = fix.choose {
        choose_at(
            app,
            ui,
            key,
            choose.span_start,
            choose.span_end,
            choose.param,
        );
    } else if !fix.edits.is_empty() {
        run_quick_fix(app, ui, key, fix.edits);
    }
}

fn toggle_side(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let visible = {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        let visible = !quest.side.visible;
        quest.side.visible = visible;
        quest.side_pref = Some(visible);
        side::set_visible(ui, &quest.side, visible);
        let button = quest.side_button;
        ui[button].set_checked(visible);
        if visible {
            let width = quest.side.width;
            ui[quest.side.panel].set_bounds(0, 0, width, 200);
        }
        visible
    };
    ui.relayout(app.form);
    let measured = app.documents[index]
        .quest
        .as_ref()
        .filter(|quest| quest.side.visible)
        .and_then(|quest| ui.widget_rect(quest.side.panel).map(|rect| rect.width))
        .filter(|width| *width >= 120);
    if let Some(measured) = measured
        && let Some(quest) = app.documents[index].quest.as_mut()
    {
        quest.side.width = measured;
    }
    if let Some(quest) = app.documents[index].quest.as_mut() {
        side::refresh_layout(ui, &mut quest.side);
    }
    let prefs = app.documents[index]
        .quest
        .as_ref()
        .map(|quest| (quest.side_pref, quest.side.width));
    if let Some((side_pref, side_width)) = prefs
        && let Some(open) = app.open.as_ref()
    {
        let project_key = crate::settings::Settings::project_key(&open.path);
        let entry = app
            .settings
            .quest_side_panels
            .entry(project_key)
            .or_default();
        entry.visible = side_pref;
        entry.width = Some(side_width);
        app.save_settings(ui);
    }
    status::set_message(
        ui,
        app.status,
        if visible {
            "Showed references panel"
        } else {
            "Hid references panel"
        },
    );
}

fn handle_resize(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey, width: i32, _height: i32) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_mut() else {
        return;
    };
    let changed = quest.doc_width != width;
    quest.doc_width = width.max(0);
    let before = quest.side.visible;
    apply_side_visibility(ui, quest);
    if quest.side.visible != before {
        ui.relayout(app.form);
    }
    layout_header(ui, quest, width);
    side::refresh_layout(ui, &mut quest.side);
    if changed {
        let current = quest.side.width;
        let measured = ui
            .widget_rect(quest.side.panel)
            .map(|rect| rect.width)
            .filter(|rect_width| *rect_width >= 120)
            .unwrap_or(current);
        if quest.side.visible && measured != current {
            quest.side.width = measured;
            side::refresh_layout(ui, &mut quest.side);
        }
    }
}

/// Opens Insert Reference… for a quest document.
pub(crate) fn open_insert_reference(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    pick::open_insert_reference(app, ui, key);
}

fn handle_insert_reference(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    pick::open_insert_reference(app, ui, key);
}

fn handle_picked(app: &mut App, ui: &mut Ui<Msg>, row: usize) {
    pick::finish_pick(app, ui, row);
}

impl App {
    /// Opens (or reactivates) a quest editor document and places the caret on
    /// `line` (1-based) or at the definition of `state`, when given.
    pub(crate) fn open_quest_at(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        line: Option<u32>,
        state: Option<&str>,
    ) {
        self.open_quest_at_mode(ui, key, line, state, false);
    }

    /// Opens a quest in the preview tab (single-click navigation).
    pub(crate) fn open_quest_at_preview(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        line: Option<u32>,
        state: Option<&str>,
    ) {
        self.open_quest_at_mode(ui, key, line, state, true);
    }

    fn open_quest_at_mode(
        &mut self,
        ui: &mut Ui<Msg>,
        key: &Key,
        line: Option<u32>,
        state: Option<&str>,
        preview: bool,
    ) {
        let exists = self
            .open
            .as_ref()
            .is_some_and(|open| open.project.quests.contains_key(key));
        if !exists {
            status::set_message(ui, self.status, "Quest not found".to_owned());
            return;
        }
        let doc = DocKey::Quest(key.clone());
        if preview {
            self.open_document_preview(doc.clone(), ui);
        } else {
            self.open_document(doc.clone(), ui);
        }
        let Some(index) = doc_index(self, &doc) else {
            return;
        };
        let Some(quest) = self.documents[index].quest.as_mut() else {
            return;
        };
        if line.is_some() || state.is_some_and(|state| !state.is_empty()) {
            quest.active_tab = 0;
            let pages = quest.pages;
            ui[pages].set_selected_index(0);
        }
        let memo = quest.memo;
        let target = if let Some(line) = line {
            Some(line_start_byte(ui[memo].text(), line))
        } else {
            state
                .filter(|state| !state.is_empty())
                .and_then(|state| {
                    quest
                        .analysis
                        .parsed
                        .ast
                        .state(quest.dialect, state)
                        .map(|state| {
                            (
                                state.name.clone(),
                                quest.analysis.parsed.line_col(state.name_span.start).line,
                            )
                        })
                })
                .map(|(name, line)| {
                    let text = ui[memo].text();
                    let start = line_start_byte(text, line);
                    let line_text = text
                        .get(start..)
                        .unwrap_or("")
                        .split('\n')
                        .next()
                        .unwrap_or("");
                    start + line_text.find(&name).unwrap_or(0)
                })
        };
        if let Some(byte) = target {
            ui[memo].set_caret_byte(byte);
        }
        ui.focus(memo);
        self.quest_focused
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let display = self
            .open
            .as_ref()
            .map(|open| crate::tooltips::quest_display_name(&open.project, key))
            .unwrap_or_else(|| key.as_str().to_owned());
        status::set_message(ui, self.status, format!("Opened {display}"));
    }

    /// Handles messages from quest editor documents (M8 C).
    pub(crate) fn handle_quest_message(&mut self, ui: &mut Ui<Msg>, message: QuestMsg) {
        match message {
            QuestMsg::TextChanged { doc, text } => {
                if let Some(index) = doc_index(self, &doc) {
                    record_user_change(self, ui, index, text);
                }
            }
            QuestMsg::CompletionAccepted { doc, text } => {
                handle_completion_accepted(self, ui, &doc, &text);
            }
            QuestMsg::GotoState { doc, offset } => match offset {
                Some(byte) => goto_state_at_offset(self, ui, &doc, byte, true, false),
                None => goto_state_at_caret(self, ui, &doc),
            },
            QuestMsg::LinkClick { doc, byte } => {
                goto_state_at_offset(self, ui, &doc, byte, true, true);
            }
            QuestMsg::FindReferences { doc, offset } => match offset {
                Some(byte) => open_reference_list_at(self, ui, &doc, byte),
                None => open_reference_list(self, ui, &doc),
            },
            QuestMsg::RenameState { doc, offset } => open_rename_dialog(self, ui, &doc, offset),
            QuestMsg::RenameText { doc, text } => {
                let Some(index) = doc_index(self, &doc) else {
                    return;
                };
                let Some(quest) = self.documents[index].quest.as_ref() else {
                    return;
                };
                let dialect = quest.dialect;
                let source = quest.current.clone();
                let Some(dialog) = self.documents[index]
                    .quest
                    .as_mut()
                    .and_then(|q| q.rename.as_mut())
                else {
                    return;
                };
                dialog.text = text;
                let _ = update_rename_dialog(ui, dialog, &source, dialect);
            }
            QuestMsg::RenameResult { doc, result } => {
                if result == ModalResult::Ok {
                    apply_rename_dialog(self, ui, &doc);
                } else if let Some(index) = doc_index(self, &doc)
                    && let Some(quest) = self.documents[index].quest.as_mut()
                {
                    quest.rename = None;
                }
            }
            QuestMsg::ReferenceActivate { doc, row } => {
                handle_reference_activate(self, ui, &doc, row);
            }
            QuestMsg::ReferenceResult { doc, result } => {
                let _ = result;
                if let Some(index) = doc_index(self, &doc)
                    && let Some(quest) = self.documents[index].quest.as_mut()
                {
                    quest.reference_list = None;
                }
            }
            QuestMsg::MetaTitle { doc, text } => {
                update_quest_meta_field(self, ui, &doc, text);
            }
            QuestMsg::TabSelected { doc, index } => {
                if let Some(doc_index) = doc_index(self, &doc)
                    && let Some(quest) = self.documents[doc_index].quest.as_mut()
                {
                    quest.active_tab = index.min(1);
                    let pages = quest.pages;
                    ui[pages].set_selected_index(quest.active_tab);
                    if quest.active_tab == 1 {
                        let canvas = quest.graph_canvas;
                        ui.focus(canvas);
                        if quest.graph_stale {
                            rebuild_graph(ui, quest);
                            quest.graph_stale = false;
                        } else {
                            redraw_graph(ui, quest);
                        }
                    }
                }
            }
            QuestMsg::GraphMouse { doc, event } => {
                handle_graph_mouse(self, ui, &doc, event);
            }
            QuestMsg::GraphPan { doc, dx, dy } => {
                if let Some(quest) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.quest.as_mut())
                {
                    quest.graph_pan.0 += dx as f32;
                    quest.graph_pan.1 += dy as f32;
                    clamp_graph_pan(quest);
                    quest.graph_user_interacted = true;
                    redraw_graph(ui, quest);
                }
            }
            QuestMsg::GraphZoom { doc, factor } => {
                if let Some(quest) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.quest.as_mut())
                {
                    let anchor = Point::new(quest.graph_size.0 / 2, quest.graph_size.1 / 2);
                    let (pan, zoom) =
                        graph::zoom_around(quest.graph_pan, quest.graph_zoom, anchor, factor);
                    quest.graph_pan = pan;
                    quest.graph_zoom = zoom;
                    clamp_graph_pan(quest);
                    quest.graph_user_interacted = true;
                    redraw_graph(ui, quest);
                }
            }
            QuestMsg::GraphFit { doc } => {
                if let Some(quest) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.quest.as_mut())
                {
                    let (pan, zoom) =
                        graph::fit_view(&quest.graph, quest.graph_size.0, quest.graph_size.1);
                    quest.graph_pan = pan;
                    quest.graph_zoom = zoom;
                    quest.graph_fitted = true;
                    quest.graph_user_interacted = false;
                    redraw_graph(ui, quest);
                }
            }
            QuestMsg::GraphScroll {
                doc,
                horizontal,
                pos,
            } => {
                if let Some(quest) = self
                    .documents
                    .iter_mut()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.quest.as_mut())
                {
                    if horizontal {
                        quest.graph_pan.0 = GRAPH_SCROLL_MARGIN - pos as f32;
                    } else {
                        quest.graph_pan.1 = GRAPH_SCROLL_MARGIN - pos as f32;
                    }
                    quest.graph_user_interacted = true;
                    redraw_graph(ui, quest);
                }
            }
            QuestMsg::GraphResize { doc, width, height } => {
                handle_graph_resize(self, ui, &doc, width, height);
            }
            QuestMsg::TranslateRequest { doc } => {
                if let DocKey::Quest(key) = doc {
                    open_translation_report(self, ui, &key);
                }
            }
            QuestMsg::TranslateLossActivate { doc, row } => {
                let line = self
                    .quest_translate_dialog
                    .as_ref()
                    .and_then(|dialog| dialog.loss_lines.get(row).copied().flatten());
                if let (Some(line), DocKey::Quest(key)) = (line, doc) {
                    self.open_quest_at(ui, &key, Some(line), None);
                    let display = self
                        .open
                        .as_ref()
                        .map(|open| crate::tooltips::quest_display_name(&open.project, &key))
                        .unwrap_or_else(|| key.as_str().to_owned());
                    status::set_message(ui, self.status, format!("{display} line {line}"));
                }
            }
            QuestMsg::TranslateResult { result } => {
                let Some(dialog) = self.quest_translate_dialog.take() else {
                    return;
                };
                if result == ModalResult::Ok {
                    let target = dialog.target.clone();
                    let to = dialog.to;
                    let text = dialog.result.text.clone();
                    apply_translation(self, ui, &target, text, to);
                    status::set_message(
                        ui,
                        self.status,
                        format!("Translated {target} to {}", dialect_label(to)),
                    );
                }
            }
            QuestMsg::CaretMoved { doc, caret } => {
                handle_caret_moved(self, ui, &doc, caret);
            }
            QuestMsg::ChipClick { doc, event } => {
                handle_chip_click(self, ui, &doc, event);
            }
            QuestMsg::OpenReference { doc, kind, key } => {
                open_reference(self, ui, &doc, kind, &key);
            }
            QuestMsg::ChangeReference {
                doc,
                span_start,
                span_end,
                kind,
                param,
            } => {
                let anchor = choice_fix_anchor(self, ui, &doc, span_start);
                let current = self
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.quest.as_ref())
                    .and_then(|quest| {
                        quest
                            .chip_refs
                            .iter()
                            .find(|chip| chip.span.start == span_start)
                            .map(|chip| chip.key.clone())
                    });
                pick::open_change(
                    self,
                    ui,
                    &doc,
                    span_start,
                    span_end,
                    kind,
                    param,
                    current.as_deref(),
                    anchor,
                );
            }
            QuestMsg::FindUses { doc, kind, key } => {
                find_uses(self, ui, &doc, kind, &key);
            }
            QuestMsg::ShowInProjectTree { doc, kind, key } => {
                let _ = doc;
                show_reference_in_tree(self, ui, kind, &key);
            }
            QuestMsg::InsertReference { doc } => {
                handle_insert_reference(self, ui, &doc);
            }
            QuestMsg::ToggleSide { doc } => {
                toggle_side(self, ui, &doc);
            }
            QuestMsg::Resize { doc, width, height } => {
                handle_resize(self, ui, &doc, width, height);
            }
            QuestMsg::StateClick { doc, row } => {
                handle_state_click(self, ui, &doc, row);
            }
            QuestMsg::UsedClick { doc, node } => {
                handle_used_click(self, ui, &doc, node);
            }
            QuestMsg::UsedActivate { doc, node } => {
                handle_used_activate(self, ui, &doc, node);
            }
            QuestMsg::UsedContext { doc, node, point } => {
                handle_used_context(self, ui, &doc, node, point);
            }
            QuestMsg::UsedAction { doc, node, action } => {
                handle_used_action(self, ui, &doc, node, action);
            }
            QuestMsg::QuickFix { doc } => {
                quick_fix_at_caret(self, ui, &doc);
            }
            QuestMsg::RunQuickFix { doc, edits } => {
                run_quick_fix(self, ui, &doc, edits);
            }
            QuestMsg::ChooseAt {
                doc,
                span_start,
                span_end,
                param,
            } => {
                choose_at(self, ui, &doc, span_start, span_end, param);
            }
            QuestMsg::ChangeAtCaret { doc } => {
                change_at_caret(self, ui, &doc);
            }
            QuestMsg::Picked(row) => {
                handle_picked(self, ui, row);
            }
            QuestMsg::PickCancelled => {
                pick::cancel_pick(self, ui);
            }
        }
    }
}
