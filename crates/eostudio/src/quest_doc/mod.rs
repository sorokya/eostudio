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
pub(crate) mod translate;

use std::sync::{Arc, Mutex};

use bevel::{
    Align, Bevel, Button, Canvas, ColorRole, Column, CompletionContext,
    CompletionItem as BevelCompletionItem, CompletionKind, CompletionStyle, DockPanel, Edit,
    FormId, Handle, Key as BevelKey, KeyEvent, Label, ListItem, ListView, ListViewStyle, Memo,
    ModalResult, MouseButton, MouseKind, PageControl, Panel, Point, ScrollBar, ScrollBars,
    Signature, SignatureContext, TabSheet, Ui,
};
use eostudio_core::edit::{Command as EditCommand, RecordRef, UndoStack};
use eostudio_core::keys::Key;
use eostudio_core::project::{Project, QuestDialect as CoreQuestDialect, QuestSource};
use eostudio_quest::{
    Analysis, CallKind, Catalog, CompletionContext as QuestCompletionContext, CompletionItemKind,
    Dialect, ParamType, StateOccurrence, StateOccurrenceKind, TextEdit, analyze, complete,
    find_references, goto_state, parse, rename_state, signature_help, state_at,
};

use crate::app::App;
use crate::documents::{DocKey, Document, document_title};
use crate::msg::{Msg, QuestMsg};
use crate::shell::status;

pub(crate) use env::QuestEnvData;
use env::QuestEnvView;
use graph::QuestGraph;
pub use translate::QuestTranslationDialog;

const MONO_FONT: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/bevel-mono.bvf");

/// The completion item that opens the M5 coordinate picker for a coordinate argument.
pub const PICK_ON_MAP_LABEL: &str = "Pick on Map\u{2026}";

/// One undo/redo snapshot of a quest document, including its dialect.
#[derive(Debug, Clone)]
pub struct QuestSnapshot {
    pub text: String,
    pub dialect: Dialect,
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
    /// Read-only state-flow graph tab state (M8 D).
    pub active_tab: usize,
    pub graph_canvas: Handle<Canvas<Msg>>,
    pub graph_hbar: Handle<ScrollBar<Msg>>,
    pub graph_vbar: Handle<ScrollBar<Msg>>,
    pub graph_zoom_label: Handle<Label>,
    pub graph: QuestGraph,
    pub graph_pan: (f32, f32),
    pub graph_zoom: f32,
    pub graph_fitted: bool,
    pub graph_user_interacted: bool,
    pub graph_size: (i32, i32),
    pub graph_drag: Option<GraphDrag>,
    pub selected_state: Option<usize>,
    pub hover_state: Option<usize>,
    pub hover_edge: Option<usize>,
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

fn write_project_source(app: &mut App, key: &Key, dialect: Dialect, text: &str) -> Option<u64> {
    let key = key.clone();
    let new_source = QuestSource {
        dialect: core_dialect(dialect),
        text: text.to_owned(),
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
    let highlighter = highlight::highlighter(&analysis, &env);
    let decorations = highlight::decorations(&analysis);
    let chips = highlight::chips(&analysis, &env);
    doc.analysis = analysis;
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

fn redraw_graph(ui: &mut Ui<Msg>, doc: &QuestDoc) {
    let canvas = doc.graph_canvas;
    let graph = &doc.graph;
    let pan = doc.graph_pan;
    let zoom = doc.graph_zoom;
    let selected = doc.selected_state;
    let hover = doc.hover_state;
    let hover_edge = doc.hover_edge;
    let canvas_size = doc.graph_size;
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
    );
    ui[canvas].draw(move |drawing| {
        graph::draw_prepared(drawing, &paint);
    });
    sync_graph_scrollbars(ui, doc);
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
    let title = crate::tooltips::quest_header_name(project, &doc.key);
    if ui[doc.title_label].caption() != title {
        ui[doc.title_label].set_caption(title);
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

fn is_dirty(doc: &QuestDoc) -> bool {
    doc.current != doc.saved || doc.dialect != doc.saved_dialect
}

fn completion_source(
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
        if context.trigger == bevel::CompletionTrigger::Auto
            && !matches!(result.context, QuestCompletionContext::Argument { .. })
        {
            return Vec::new();
        }
        let mut items = Vec::new();
        for item in result.items {
            let kind = match item.kind {
                CompletionItemKind::Keyword => CompletionKind::Keyword,
                CompletionItemKind::Action => CompletionKind::Method,
                CompletionItemKind::Rule => CompletionKind::Property,
                CompletionItemKind::State => CompletionKind::Type,
                CompletionItemKind::Reference => CompletionKind::Field,
            };
            let mut entry = BevelCompletionItem::new(item.label.clone(), kind);
            if let Some(detail) = item.detail {
                entry = entry.detail(detail);
            }
            if item.insert_text != item.label {
                entry = entry.insert(item.insert_text.clone());
            }
            entry = entry.replace_range(
                char_index_for_byte(context.text, result.replace.start),
                char_index_for_byte(context.text, result.replace.end),
            );
            if item.kind == CompletionItemKind::Reference
                && let Some(reference) = eostudio_quest::SymbolicRef::parse(&item.insert_text)
            {
                entry = entry
                    .image(env.icon(reference.kind, &reference.key))
                    .match_text(reference_match_text(&item.insert_text, context.prefix));
            }
            items.push(entry);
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

fn reference_match_text(insert: &str, prefix: &str) -> String {
    let stripped = insert.strip_prefix('@').unwrap_or(insert);
    let key_part = insert.rsplit(':').next().unwrap_or(insert);
    if prefix.is_empty() {
        return key_part.to_owned();
    }
    let lower = prefix.to_ascii_lowercase();
    if stripped.to_ascii_lowercase().starts_with(&lower) {
        stripped.to_owned()
    } else {
        key_part.to_owned()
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

fn key_hook(doc: Key) -> impl Fn(&KeyEvent) -> Option<Msg> + 'static {
    move |event: &KeyEvent| {
        if !event.pressed || event.modifiers.ctrl || event.modifiers.alt || event.modifiers.logo {
            return None;
        }
        match event.key {
            BevelKey::F(12) if event.modifiers.shift => {
                Some(Msg::Quest(QuestMsg::FindReferences {
                    doc: DocKey::Quest(doc.clone()),
                }))
            }
            BevelKey::F(12) => Some(Msg::Quest(QuestMsg::GotoState {
                doc: DocKey::Quest(doc.clone()),
            })),
            BevelKey::F(2) => Some(Msg::Quest(QuestMsg::RenameState {
                doc: DocKey::Quest(doc.clone()),
            })),
            _ => None,
        }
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
    let dialect = env::dialect_of(&source);
    let text = source.text.clone();
    let revision = project.revision();
    let snapshot = Arc::new(env::QuestEnvData::new(
        project.clone(),
        app.ref_ui.service(),
    ));
    let data = Arc::new(Mutex::new(snapshot.clone()));
    let title = document_title(Some(&project), key);
    let id = key.panel_id();
    let doc_key = key.clone();
    let quest_key_capture = quest_key.clone();
    let mono = bevel::Font::from_bytes(MONO_FONT).ok();
    let mut body = Memo::new(text.clone())
        .accessible_name("Quest source")
        .word_wrap(false)
        .line_numbers(true)
        .scroll_bars(ScrollBars::Both)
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
        .on_key(key_hook(quest_key_capture))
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
            .hint(format!("Key: {}", quest_key.as_str())),
        content,
    );

    // Editor header: shared padded strip with the quest title, plain format detail,
    // optional title metadata and the translation command.
    let header = crate::shell::doc_header::build(
        ui,
        root,
        crate::tooltips::quest_header_name(&project, quest_key),
        dialect_detail(dialect),
        72,
    );
    let header_panel = header.panel;
    let title_label_handle = header.title;
    let dialect_label_handle = header.detail;
    ui.add(
        header_panel,
        Label::new("&Title:")
            .hint("Display title used in the project tree and tab. Leave empty to use the questname in the source.")
            .bounds(12, 51, 38, 14),
    );
    let title_edit = ui.add(
        header_panel,
        Edit::new(meta.title)
            .accessible_name("Title")
            .hint("Display title used in the project tree and tab. Defaults to the questname in the source; type here to override it.")
            .max_length(120)
            .bounds(54, 47, 220, 21)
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
    let translate_caption = match dialect {
        Dialect::Original => "Translate to EO+\u{2026}",
        Dialect::EoPlus => "Translate to Original\u{2026}",
    };
    let translate_button = ui.add(
        header_panel,
        Button::new(translate_caption)
            .bounds(284, 46, 156, 22)
            .on_click(Msg::Quest(QuestMsg::TranslateRequest {
                doc: doc_key.clone(),
            })),
    );

    let pages = ui.add(
        root,
        PageControl::new()
            .ctrl_tab_pages(false)
            .accessible_name("Quest tabs")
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
    let memo = ui.add(
        source_sheet,
        body.align(Align::Client).bounds(0, 0, 640, 200),
    );
    let graph_toolbar = ui.add(
        graph_sheet,
        Panel::new().align(Align::Top).bounds(0, 0, 640, 28),
    );
    ui.add(
        graph_toolbar,
        Button::new("Zoom Out")
            .bounds(6, 3, 76, 22)
            .on_click(Msg::Quest(QuestMsg::GraphZoom {
                doc: doc_key.clone(),
                factor: 1.0 / 1.25,
            })),
    );
    ui.add(
        graph_toolbar,
        Button::new("Zoom In")
            .bounds(86, 3, 70, 22)
            .on_click(Msg::Quest(QuestMsg::GraphZoom {
                doc: doc_key.clone(),
                factor: 1.25,
            })),
    );
    ui.add(
        graph_toolbar,
        Button::new("Fit to Window")
            .bounds(160, 3, 100, 22)
            .on_click(Msg::Quest(QuestMsg::GraphFit {
                doc: doc_key.clone(),
            })),
    );
    let graph_zoom_label = ui.add(
        graph_toolbar,
        Label::new("100%")
            .auto_size(false)
            .show_accel_char(false)
            .bounds(268, 7, 64, 14),
    );
    ui.add(
        graph_toolbar,
        Label::new("Read-only overview · Drag to move, + and \u{2212} to zoom")
            .auto_size(false)
            .show_accel_char(false)
            .text_color(ColorRole::GrayText)
            .bounds(340, 7, 380, 14),
    );
    let graph_host = ui.add(
        graph_sheet,
        Panel::new().align(Align::Client).bounds(0, 0, 640, 200),
    );
    let graph_canvas = ui.add(
        graph_host,
        Canvas::new()
            .accessible_name("Quest state graph")
            .focusable(true)
            .align(Align::Client)
            .color(graph::BACKGROUND)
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
            .accessible_name("Scroll graph horizontally")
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
            .accessible_name("Scroll graph vertically")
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
        active_tab: 0,
        graph_canvas,
        graph_hbar,
        graph_vbar,
        graph_zoom_label,
        graph,
        graph_pan: (24.0, 24.0),
        graph_zoom: 1.0,
        graph_fitted: false,
        graph_user_interacted: false,
        graph_size: (0, 0),
        graph_drag: None,
        selected_state: None,
        hover_state: None,
        hover_edge: None,
    };
    refresh_presentation(ui, &mut doc);
    sync_header(ui, &mut doc, &project);
    rebuild_graph(ui, &mut doc);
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
}

fn push_undo(quest: &mut QuestDoc) {
    quest.undo.push(QuestSnapshot {
        text: quest.current.clone(),
        dialect: quest.dialect,
    });
    if quest.undo.len() > 200 {
        quest.undo.remove(0);
    }
    quest.redo.clear();
}

fn restore_snapshot(ui: &mut Ui<Msg>, quest: &mut QuestDoc, snapshot: &QuestSnapshot) {
    quest.dialect = snapshot.dialect;
    replace_source(ui, quest, &snapshot.text, None);
}

fn after_source_changed(app: &mut App, ui: &mut Ui<Msg>, index: usize) {
    let (key, current, dialect) = {
        let Some(quest) = app.documents[index].quest.as_ref() else {
            return;
        };
        (quest.key.clone(), quest.current.clone(), quest.dialect)
    };
    let revision = write_project_source(app, &key, dialect, &current);
    let project = app.open.as_ref().map(|open| open.project.clone());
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
        rebuild_graph(ui, quest);
        if let Some(project) = project.as_deref() {
            sync_header(ui, quest, project);
        }
        document.dirty = is_dirty(quest);
        let panel = document.panel;
        let dirty = document.dirty;
        ui.set_panel_dirty(panel, dirty);
        if let Some(project) = project.as_deref() {
            let title = crate::tooltips::quest_display_name(project, &quest.key);
            ui.set_panel_title(panel, title);
        }
    }
    app.schedule_validation(ui, Some(RecordRef::new("quests".to_owned(), key)), false);
    app.refresh_commands(ui);
    app.refresh_window_menu(ui);
    app.sync_caption(ui);
}

fn record_user_change(app: &mut App, ui: &mut Ui<Msg>, index: usize, text: String) {
    let changed = {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        if quest.current == text {
            false
        } else {
            push_undo(quest);
            quest.current = text;
            true
        }
    };
    if !changed {
        return;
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
            replace_source(ui, quest, &new_text, None);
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
    quest.current = source.text.clone();
    quest.saved = source.text.clone();
    quest.saved_dialect = dialect;
    quest.dialect = dialect;
    quest.undo.clear();
    quest.redo.clear();
    ui[quest.memo].set_text(source.text.clone());
}

/// Updates quest saved points except for quests whose files were kept dirty.
pub fn mark_saved_except(app: &mut App, excluded: &std::collections::BTreeSet<String>) {
    for document in &mut app.documents {
        if let Some(quest) = document.quest.as_mut() {
            let path = format!("quests/{}.{}", quest.key, quest.dialect.extension());
            if excluded.contains(&path) {
                continue;
            }
            quest.saved = quest.current.clone();
            quest.saved_dialect = quest.dialect;
        }
    }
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
        let snapshot = QuestSnapshot {
            text: source.text.clone(),
            dialect,
        };
        restore_snapshot(ui, quest, &snapshot);
        quest.saved = source.text.clone();
        quest.saved_dialect = dialect;
        *quest.data.lock().unwrap_or_else(|error| error.into_inner()) = rebuilt.clone();
        quest.snapshot_revision = revision;
        refresh_presentation(ui, quest);
        rebuild_graph(ui, quest);
        sync_header(ui, quest, &project);
        app.documents[index].undo = UndoStack::new();
        app.documents[index].save_point = app.documents[index].undo.save_point();
        app.documents[index].save_cursor = 0;
        app.documents[index].dirty = false;
        let panel = app.documents[index].panel;
        ui.set_panel_dirty(panel, false);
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
            .map(|source| (source.text.clone(), env::dialect_of(source)));
        let document = &mut app.documents[index];
        let Some(quest) = document.quest.as_mut() else {
            continue;
        };
        let mut source_changed = false;
        if let Some((source_text, source_dialect)) = source {
            let was_clean = !is_dirty(quest);
            if source_text != quest.current || source_dialect != quest.dialect {
                quest.dialect = source_dialect;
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
            rebuild_graph(ui, quest);
        }
        sync_header(ui, quest, &project);
        document.dirty = is_dirty(quest);
        let panel = document.panel;
        let dirty = document.dirty;
        ui.set_panel_dirty(panel, dirty);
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
            let chips = highlight::chips(&quest.analysis, &env);
            ui[quest.memo].set_chips(chips);
        }
    }
}

fn jump_to_span(ui: &mut Ui<Msg>, doc: &QuestDoc, start: usize, end: usize) {
    let start_char = char_index_for_byte(&doc.current, start);
    let end_char = char_index_for_byte(&doc.current, end);
    ui[doc.memo].select(start_char, end_char.max(start_char));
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
    let location = goto_state(&quest.analysis.parsed, offset).or_else(|| {
        state_at(&quest.analysis.parsed, offset).and_then(|occurrence| {
            quest
                .analysis
                .ast()
                .state(quest.dialect, &occurrence.state)
                .map(|state| eostudio_quest::Location {
                    name: state.name.clone(),
                    span: state.name_span,
                })
        })
    });
    let Some(location) = location else {
        status::set_message(
            ui,
            app.status,
            "Place the caret on a state name or goto target",
        );
        return;
    };
    let line = quest.analysis.parsed.line_col(location.span.start).line;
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
        .size(width, height)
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
            .style(ListViewStyle::Report)
            .row_height(crate::list_style::TEXT_ROW_HEIGHT)
            .row_select(true)
            .hide_selection(false)
            .show_header(true)
            .bounds(12, 34, width - 24, height - 84)
            .column(Column::new("Occurrence").width(300))
            .column(Column::new("Where").width(150))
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
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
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

fn open_rename_dialog(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let offset = ui[quest.memo].caret_byte();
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
        .size(width, height)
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
            .bounds(width - 12 - 78 - 8 - 78, height - 30 - 23, 78, 23),
    );
    form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(width - 12 - 78, height - 30 - 23, 78, 23),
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
            if let Err(error) = app.execute_project_command_coalesced(ui, command, true) {
                status::set_message(ui, app.status, format!("Metadata edit failed: {error}"));
            } else if let Some(project) = app.open.as_ref().map(|open| open.project.clone()) {
                let title = crate::tooltips::quest_display_name(&project, &quest_key);
                if let Some(index) = doc_index(app, key) {
                    let panel = app.documents[index].panel;
                    ui.set_panel_title(panel, title);
                    if let Some(quest) = app.documents[index].quest.as_mut() {
                        sync_header(ui, quest, &project);
                    }
                }
                app.refresh_window_menu(ui);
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
                        if ui[canvas].accessible_description_text() != Some(line.as_str()) {
                            ui[canvas].set_accessible_description(line.clone());
                        }
                        status_hint = Some(line);
                    }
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
                        ui[pages].set_active_page(0);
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
        MouseKind::WheelPixels { x: _, y } => {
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
            ui[pages].set_active_page(0);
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
            QuestMsg::GotoState { doc } => goto_state_at_caret(self, ui, &doc),
            QuestMsg::FindReferences { doc } => open_reference_list(self, ui, &doc),
            QuestMsg::RenameState { doc } => open_rename_dialog(self, ui, &doc),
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
                    ui[pages].set_active_page(quest.active_tab);
                    if quest.active_tab == 1 {
                        let canvas = quest.graph_canvas;
                        ui.focus(canvas);
                        redraw_graph(ui, quest);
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
        }
    }
}
