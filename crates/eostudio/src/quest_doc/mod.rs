//! Quest editor documents (M8 C, DESIGN.md §6.6).
//!
//! A quest source (`quests/<key>.oqf|.eqf`) opens as a bevel `Memo` with catalogue-driven
//! highlighting, reference chips, diagnostic squiggles, completion and signature hints,
//! F12 go-to-state, Shift+F12 references, F2 state rename, document undo/redo and save.
//! The language core is `eostudio-quest`; project lookups go through B's
//! [`eostudio_core::quest::ProjectQuestEnv`] via the small icon-carrying wrapper in [`env`].

mod env;
mod highlight;

use std::sync::{Arc, Mutex};

use bevel::{
    Button, Column, CompletionContext, CompletionItem as BevelCompletionItem, CompletionKind,
    CompletionStyle, DockPanel, Edit, FormId, Handle, Key as BevelKey, KeyEvent, Label, ListItem,
    ListView, ListViewStyle, Memo, ModalResult, ScrollBars, Signature, SignatureContext, Ui,
};
use eostudio_core::edit::RecordRef;
use eostudio_core::keys::Key;
use eostudio_core::project::{Project, QuestSource};
use eostudio_quest::{
    Analysis, CallKind, CompletionContext as QuestCompletionContext, CompletionItemKind, Dialect,
    ParamType, StateOccurrence, StateOccurrenceKind, TextEdit, analyze, complete, find_references,
    goto_state, parse, rename_state, signature_help, state_at,
};

use crate::app::App;
use crate::documents::{DocKey, Document, document_title};
use crate::msg::{Msg, QuestMsg};
use crate::shell::status;

use env::{QuestEnvData, QuestEnvView};

const MONO_FONT: &[u8] = include_bytes!("../../../../../bevel/assets/fonts/bevel-mono.bvf");

/// The completion item that opens the M5 coordinate picker for a coordinate argument.
pub const PICK_ON_MAP_LABEL: &str = "Pick on map\u{2026}";

/// One open quest document's state.
pub struct QuestDoc {
    pub key: Key,
    pub dialect: Dialect,
    pub memo: Handle<Memo<Msg>>,
    pub data: Arc<Mutex<Arc<QuestEnvData>>>,
    pub current: String,
    pub saved: String,
    pub undo: Vec<String>,
    pub redo: Vec<String>,
    pub analysis: Analysis,
    pub snapshot_revision: u64,
    pub pending_pick: Option<QuestPickRequest>,
    pub rename: Option<QuestRenameDialog>,
    pub reference_list: Option<QuestReferenceList>,
}

impl std::fmt::Debug for QuestDoc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuestDoc")
            .field("key", &self.key)
            .field("dialect", &self.dialect)
            .field("dirty", &(self.current != self.saved))
            .field("undo", &self.undo.len())
            .field("redo", &self.redo.len())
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

fn doc_index(app: &App, key: &DocKey) -> Option<usize> {
    app.documents
        .iter()
        .position(|document| &document.key == key)
}

fn write_project_source(app: &mut App, key: &Key, text: &str) -> Option<u64> {
    let key = key.clone();
    let text = text.to_owned();
    let revision = app.edit_project(|project, refs| {
        if let Some(source) = project.quests.get(&key).cloned() {
            let source = QuestSource {
                dialect: source.dialect,
                text,
            };
            project.insert_quest(key.clone(), source.clone());
            refs.update_quest(&key, Some(&source));
        }
        project.revision()
    })?;
    Some(revision)
}

fn refresh_presentation(ui: &mut Ui<Msg>, doc: &mut QuestDoc) {
    let snapshot = doc.snapshot();
    let env = snapshot.env();
    let analysis = analyze(&doc.current, doc.dialect, env.catalog(), Some(&env));
    let highlighter = highlight::highlighter(&analysis, &env);
    let decorations = highlight::decorations(&analysis);
    let chips = highlight::chips(&analysis, &env);
    doc.analysis = analysis;
    ui[doc.memo].set_highlighter(Some(highlighter));
    ui[doc.memo].set_decorations(decorations);
    ui[doc.memo].set_chips(chips);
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
        let env = snapshot.env();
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
        let env = snapshot.env();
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
    let dialect = env::dialect_of(&source);
    let text = source.text.clone();
    let project = open.project.clone();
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
    let (panel, memo) = ui.dock_document(app.dock, DockPanel::new(title.as_str()).id(id), body);
    let analysis = {
        let env = snapshot.env();
        analyze(&text, dialect, env.catalog(), Some(&env))
    };
    let mut doc = QuestDoc {
        key: quest_key.clone(),
        dialect,
        memo,
        data,
        current: text.clone(),
        saved: text,
        undo: Vec::new(),
        redo: Vec::new(),
        analysis,
        snapshot_revision: revision,
        pending_pick: None,
        rename: None,
        reference_list: None,
    };
    refresh_presentation(ui, &mut doc);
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

fn after_source_changed(app: &mut App, ui: &mut Ui<Msg>, index: usize) {
    let (key, current) = {
        let Some(quest) = app.documents[index].quest.as_ref() else {
            return;
        };
        (quest.key.clone(), quest.current.clone())
    };
    let revision = write_project_source(app, &key, &current);
    let rebuilt = {
        let Some(open) = app.open.as_ref() else {
            return;
        };
        revision.map(|revision| {
            (
                revision,
                Arc::new(env::QuestEnvData::new(
                    open.project.clone(),
                    app.ref_ui.service(),
                )),
            )
        })
    };
    {
        let document = &mut app.documents[index];
        let Some(quest) = document.quest.as_mut() else {
            return;
        };
        if let Some((revision, rebuilt)) = rebuilt {
            *quest.data.lock().unwrap_or_else(|error| error.into_inner()) = rebuilt;
            quest.snapshot_revision = revision;
        }
        refresh_presentation(ui, quest);
        document.dirty = quest.current != quest.saved;
        let panel = document.panel;
        let dirty = document.dirty;
        ui.set_panel_dirty(panel, dirty);
    }
    app.schedule_validation(ui, Some(RecordRef::new("quests".to_owned(), key)), false);
    app.refresh_commands(ui);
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
            quest.undo.push(quest.current.clone());
            if quest.undo.len() > 200 {
                quest.undo.remove(0);
            }
            quest.redo.clear();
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
            quest.undo.push(quest.current.clone());
            if quest.undo.len() > 200 {
                quest.undo.remove(0);
            }
            quest.redo.clear();
            replace_source(ui, quest, &new_text, caret_byte);
            true
        }
    };
    if !changed {
        return;
    }
    after_source_changed(app, ui, index);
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
        quest.redo.push(quest.current.clone());
        previous
    } else {
        let Some(next) = quest.redo.pop() else {
            status::set_message(ui, app.status, "Nothing to redo");
            return;
        };
        quest.undo.push(quest.current.clone());
        next
    };
    replace_source(ui, quest, &target, None);
    after_source_changed(app, ui, index);
    status::set_message(
        ui,
        app.status,
        if undo { "Undid edit" } else { "Redid edit" },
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

/// Updates the quest saved point after the project has been saved.
pub fn mark_saved(app: &mut App) {
    for document in &mut app.documents {
        if let Some(quest) = document.quest.as_mut() {
            quest.saved = quest.current.clone();
        }
    }
}

/// Reverts a quest document to its last saved source (close "No").
pub fn revert_document(app: &mut App, ui: &mut Ui<Msg>, key: &DocKey) {
    let Some(index) = doc_index(app, key) else {
        return;
    };
    let saved = {
        let Some(quest) = app.documents[index].quest.as_mut() else {
            return;
        };
        quest.undo.clear();
        quest.redo.clear();
        let saved = quest.saved.clone();
        replace_source(ui, quest, &saved, None);
        saved
    };
    let _ = saved;
    after_source_changed(app, ui, index);
}

/// Refreshes open quest documents when the project model changed (record names,
/// renamed keys, icons, catalog or externally rewritten quest sources).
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
            .map(|source| source.text.clone());
        let document = &mut app.documents[index];
        let Some(quest) = document.quest.as_mut() else {
            continue;
        };
        if let Some(source) = source
            && source != quest.current
        {
            let was_clean = quest.current == quest.saved;
            replace_source(ui, quest, &source, None);
            if was_clean {
                quest.saved = source;
            }
        }
        *quest.data.lock().unwrap_or_else(|error| error.into_inner()) = rebuilt.clone();
        quest.snapshot_revision = revision;
        refresh_presentation(ui, quest);
        document.dirty = quest.current != quest.saved;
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
        if let Some(snapshot) = snapshot {
            let env = snapshot.env();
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
    let env = snapshot.env();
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
    status::set_message(
        ui,
        app.status,
        format!(
            "Picked tile ({}, {}) on {}",
            tile.0,
            tile.1,
            map_key.as_str()
        ),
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
        let exists = self
            .open
            .as_ref()
            .is_some_and(|open| open.project.quests.contains_key(key));
        if !exists {
            status::set_message(ui, self.status, format!("Quest not found: {key}"));
            return;
        }
        let doc = DocKey::Quest(key.clone());
        self.open_document(doc.clone(), ui);
        let Some(index) = doc_index(self, &doc) else {
            return;
        };
        let Some(quest) = self.documents[index].quest.as_ref() else {
            return;
        };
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
        status::set_message(ui, self.status, format!("Opened Quest {key}"));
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
        }
    }
}
