//! The quest editor's record picker: changing a reference chip, Choose Item… quick fixes,
//! Replace Everywhere in This Quest and Insert Reference…

use bevel::{PickList, PickRow, Rect, Ui};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_quest::{ParamType, RefKind, SymbolicRef, TextEdit, TokenKind};

use crate::app::App;
use crate::documents::DocKey;
use crate::editor::ref_field::build_picker_rows;
use crate::msg::{Msg, QuestMsg};
use crate::shell::status;

use super::env::table_for_kind;
use super::refs::{self, kind_plural, kind_singular};

/// What a picked record is written to.
#[derive(Debug, Clone)]
pub enum QuestPickTarget {
    /// Replace a token span with `@kind:key`.
    Change { span_start: usize, span_end: usize },
    /// Insert `@kind:key` at a byte offset.
    Insert { byte: usize },
    /// Replace every occurrence of a reference to `key` with `@kind:new_key`.
    ReplaceAll { kind: RefKind, key: String },
}

/// One selectable row in the quest picker (headings and other non-selectable rows are
/// stored as `None` so row indices stay aligned with the widget).
#[derive(Debug, Clone)]
pub struct QuestPickChoice {
    pub kind: RefKind,
    pub key: Key,
    pub label: String,
    pub icon_key: Option<eostudio::thumbs::ThumbKey>,
}

/// The state of the open quest record picker.
#[derive(Debug, Clone)]
pub struct QuestPickSession {
    pub doc: DocKey,
    pub target: QuestPickTarget,
    pub rows: Vec<Option<QuestPickChoice>>,
}

/// The PickList widget owned by the main form for quest reference picking.
pub fn picker_widget() -> PickList<Msg> {
    PickList::new()
        .with_accessible_name("Choose a record")
        .with_placeholder("Filter\u{2026}")
        .visible_rows(10)
        .width(380)
        .with_empty_text("No matching records")
        .on_pick(|index| Msg::Quest(QuestMsg::Picked(index)))
        .on_cancel(Msg::Quest(QuestMsg::PickCancelled))
}

fn choices_for_kind(
    project: &Project,
    service: Option<&eostudio::thumbs::ThumbService>,
    kind: RefKind,
    param: Option<ParamType>,
) -> Vec<(QuestPickChoice, PickRow)> {
    let table = table_for_kind(kind);
    let (entries, rows) = build_picker_rows(project, table, service);
    let mut out = Vec::new();
    for (entry, row) in entries.into_iter().zip(rows) {
        let Some(key) = entry.key else {
            continue;
        };
        if param == Some(ParamType::NpcBehavior)
            && eostudio_core::quest::npc_behavior_number(project, &key).is_none()
        {
            continue;
        }
        out.push((
            QuestPickChoice {
                kind,
                key,
                label: entry.label,
                icon_key: entry.icon_key,
            },
            row,
        ));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn open_rows(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    target: QuestPickTarget,
    rows: Vec<Option<QuestPickChoice>>,
    pick_rows: Vec<PickRow>,
    anchor: Rect,
    current_key: Option<&str>,
) {
    if rows.is_empty() {
        status::set_message(ui, app.status, "No records are available to choose");
        return;
    }
    let pick = app.quest_pick;
    ui[pick].set_filter("");
    ui[pick].set_rows(pick_rows);
    ui.open_pick_list(pick, anchor);
    if let Some(current) = current_key {
        let selected = rows.iter().position(|choice| {
            choice
                .as_ref()
                .is_some_and(|choice| choice.key.as_str() == current)
        });
        if selected.is_some() {
            ui[pick].set_selected(selected);
        }
    }
    app.quest_pick_session = Some(QuestPickSession { doc, target, rows });
}

/// Opens the picker to change the reference at `span_start..span_end`.
#[allow(clippy::too_many_arguments)]
pub fn open_change(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    span_start: usize,
    span_end: usize,
    kind: RefKind,
    param: ParamType,
    current_key: Option<&str>,
    anchor: Rect,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let service = app.ref_ui.service();
    let mut rows = Vec::new();
    let mut pick_rows = Vec::new();
    for (choice, row) in choices_for_kind(&open.project, service, kind, Some(param)) {
        pick_rows.push(row);
        rows.push(Some(choice));
    }
    open_rows(
        app,
        ui,
        doc.clone(),
        QuestPickTarget::Change {
            span_start,
            span_end,
        },
        rows,
        pick_rows,
        anchor,
        current_key,
    );
}

/// Opens the picker to choose a record for a raw-number or unresolved-reference quick fix.
pub fn open_choose_at(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    span_start: usize,
    span_end: usize,
    param: ParamType,
    anchor: Rect,
) {
    let Some(kind) = param.ref_kind() else {
        return;
    };
    open_change(
        app, ui, doc, span_start, span_end, kind, param, None, anchor,
    );
}

/// Opens the picker to change the reference chip at `chip_index`.
pub fn open_change_chip(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey, chip_index: usize) {
    let Some(index) = super::doc_index(app, doc) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let Some(chip) = quest.chip_refs.get(chip_index).cloned() else {
        return;
    };
    let anchor = super::reference_anchor(ui, app.form, quest, chip.span.start);
    open_change(
        app,
        ui,
        doc,
        chip.span.start,
        chip.span.end,
        chip.kind,
        chip.param,
        Some(&chip.key),
        anchor,
    );
}

/// Opens the picker for Insert Reference…: every kind grouped with headings, inserted at
/// the caret.
pub fn open_insert_reference(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey) {
    let Some(index) = super::doc_index(app, doc) else {
        return;
    };
    let Some(quest) = app.documents[index].quest.as_ref() else {
        return;
    };
    let byte = ui[quest.memo].caret_byte();
    let anchor = super::reference_anchor(ui, app.form, quest, byte);
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let service = app.ref_ui.service();
    let mut kinds: Vec<RefKind> = RefKind::ALL.to_vec();
    kinds.sort_by_key(|kind| refs::kind_order(*kind));
    let mut rows: Vec<Option<QuestPickChoice>> = Vec::new();
    let mut pick_rows: Vec<PickRow> = Vec::new();
    for kind in kinds {
        let choices = choices_for_kind(&open.project, service, kind, None);
        if choices.is_empty() {
            continue;
        }
        pick_rows.push(PickRow::heading(kind_plural(kind)));
        rows.push(None);
        for (choice, row) in choices {
            pick_rows.push(row);
            rows.push(Some(choice));
        }
    }
    open_rows(
        app,
        ui,
        doc.clone(),
        QuestPickTarget::Insert { byte },
        rows,
        pick_rows,
        anchor,
        None,
    );
}

/// Opens the picker to replace every use of a reference in this quest.
pub fn open_replace_all(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    kind: RefKind,
    key: &str,
    anchor: Rect,
) {
    let Some(open) = app.open.as_ref() else {
        return;
    };
    let service = app.ref_ui.service();
    let mut rows = Vec::new();
    let mut pick_rows = Vec::new();
    for (choice, row) in choices_for_kind(&open.project, service, kind, None) {
        pick_rows.push(row);
        rows.push(Some(choice));
    }
    open_rows(
        app,
        ui,
        doc.clone(),
        QuestPickTarget::ReplaceAll {
            kind,
            key: key.to_owned(),
        },
        rows,
        pick_rows,
        anchor,
        Some(key),
    );
}

/// Applies the picked row to the active quest session.
pub fn finish_pick(app: &mut App, ui: &mut Ui<Msg>, row: usize) {
    let pick = app.quest_pick;
    ui.close_pick_list(pick);
    let Some(session) = app.quest_pick_session.take() else {
        return;
    };
    let Some(choice) = session
        .rows
        .get(row)
        .and_then(|choice| choice.as_ref())
        .cloned()
    else {
        return;
    };
    let reference = SymbolicRef::new(choice.kind, choice.key.as_str());
    let new_text = reference.text();
    match session.target {
        QuestPickTarget::Change {
            span_start,
            span_end,
        } => {
            let Some(index) = super::doc_index(app, &session.doc) else {
                return;
            };
            let source = app.documents[index]
                .quest
                .as_ref()
                .map(|quest| quest.current.clone())
                .unwrap_or_default();
            let edits = vec![TextEdit::new(
                eostudio_quest::Span::new(span_start, span_end),
                new_text.clone(),
            )];
            let updated = TextEdit::apply_all(&source, &edits);
            let caret = (span_start + new_text.len()).min(updated.len());
            super::apply_programmatic_change(app, ui, &session.doc, updated, Some(caret));
            status::set_message(
                ui,
                app.status,
                format!("Changed reference to {}", choice.label),
            );
        }
        QuestPickTarget::Insert { byte } => {
            let Some(index) = super::doc_index(app, &session.doc) else {
                return;
            };
            let source = app.documents[index]
                .quest
                .as_ref()
                .map(|quest| quest.current.clone())
                .unwrap_or_default();
            let edits = vec![TextEdit::new(
                eostudio_quest::Span::new(byte, byte),
                new_text.clone(),
            )];
            let updated = TextEdit::apply_all(&source, &edits);
            let caret = (byte + new_text.len()).min(updated.len());
            super::apply_programmatic_change(app, ui, &session.doc, updated, Some(caret));
            status::set_message(
                ui,
                app.status,
                format!(
                    "Inserted {} reference {}",
                    kind_singular(choice.kind).to_lowercase(),
                    choice.label
                ),
            );
        }
        QuestPickTarget::ReplaceAll { kind, key } => {
            let Some(index) = super::doc_index(app, &session.doc) else {
                return;
            };
            let Some(quest) = app.documents[index].quest.as_ref() else {
                return;
            };
            let source = quest.current.clone();
            let mut edits = Vec::new();
            for token in &quest.analysis.parsed.tokens {
                let TokenKind::Ref(current) = &token.kind else {
                    continue;
                };
                if current.kind == kind && current.key == key {
                    edits.push(TextEdit::new(token.span, new_text.clone()));
                }
            }
            if edits.is_empty() {
                return;
            }
            let caret = edits.first().map(|edit| edit.span.start);
            let count = edits.len();
            let updated = TextEdit::apply_all(&source, &edits);
            super::apply_programmatic_change(app, ui, &session.doc, updated, caret);
            status::set_message(
                ui,
                app.status,
                format!(
                    "Replaced {count} reference{} with {}",
                    if count == 1 { "" } else { "s" },
                    choice.label
                ),
            );
        }
    }
}

/// Closes the quest picker without changing anything.
pub fn cancel_pick(app: &mut App, ui: &mut Ui<Msg>) {
    let pick = app.quest_pick;
    ui.close_pick_list(pick);
    app.quest_pick_session = None;
}

/// Updates the open quest picker's row images when a thumbnail arrives.
pub fn apply_thumb_ready(app: &mut App, ui: &mut Ui<Msg>, ready: &eostudio::thumbs::ThumbReady) {
    let Some(image) = app
        .ref_ui
        .service()
        .and_then(|service| service.get(&ready.0))
    else {
        return;
    };
    let Some(session) = app.quest_pick_session.as_ref() else {
        return;
    };
    let rows: Vec<usize> = session
        .rows
        .iter()
        .enumerate()
        .filter_map(|(index, choice)| {
            choice
                .as_ref()
                .is_some_and(|choice| choice.icon_key.as_ref() == Some(&ready.0))
                .then_some(index)
        })
        .collect();
    let pick = app.quest_pick;
    for row in rows {
        ui[pick].set_row_image(row, Some(image.clone()));
    }
}

/// The form-client rectangle around a byte offset in the source memo, used to anchor the
/// picker below the reference.
pub fn anchor_from_memo(
    ui: &Ui<Msg>,
    form: bevel::FormId,
    quest: &super::QuestDoc,
    byte: usize,
) -> Rect {
    let char_index = super::char_index_for_byte(&quest.current, byte);
    let widget = ui
        .widget_rect(quest.memo)
        .unwrap_or_else(|| Rect::new(100, 100, 1, 1));
    let offset = super::client_offset(ui, form);
    let caret = ui[quest.memo]
        .caret_rect_at(char_index)
        .unwrap_or_else(|| Rect::new(0, 0, 1, 16));
    Rect::new(
        widget.x + offset.x + caret.x,
        widget.y + offset.y + caret.y + caret.height + 2,
        1,
        1,
    )
}
