//! Shared record-grid behaviour: whole-selection row commands, keyboard entry
//! cleanup, the tab-separated clipboard with its unresolved-name dialog, the
//! unified right-click menu and remembered column widths.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevel::{
    BorderStyle, Button, ComboBox, ComboStyle, FormId, Grid, Handle, Key as BevelKey, Label, Menu,
    MenuItem, ModalResult, Modifiers, Point, Rect, ScrollBox, Shortcut, Ui, WidgetId,
};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Schema};

use crate::app::{App, GridClipboard, RecordGridContext};
use crate::documents::DocKey;
use crate::editor::coord_picker;
use crate::editor::record::{
    ComputedColumn, GridColumnSpec, RowPathStep, grid_column_key, grid_column_reference_table,
    path_for_row_steps, reference_value_is_empty, set_row_value_at, slot_amount_after_item_change,
    slot_amount_bounds,
};
use crate::msg::{EditorMsg, Msg, RefMsg};
use crate::shell::status;

/// A row added from the keyboard at the end of a grid. If the user leaves it
/// without changing it, the insert is reverted and dropped from undo history.
#[derive(Debug, Clone)]
pub(crate) struct PendingGridRow {
    pub(crate) doc: DocKey,
    pub(crate) path: FieldPath,
    pub(crate) row: usize,
    pub(crate) default: Value,
}

struct GridInfo {
    grid: Handle<Grid<Msg>>,
    target: RecordRef,
    rows: Vec<Value>,
    columns: Vec<GridColumnSpec>,
    item_fields: Vec<Field>,
    fixed_len: Option<usize>,
    schema_table: String,
}

fn grid_info(app: &App, doc: &DocKey, path: &FieldPath) -> Option<GridInfo> {
    let open = app.open.as_ref()?;
    let document = app.documents.iter().find(|document| &document.key == doc)?;
    let editor = document.editor.as_ref()?;
    let binding = editor.grids.get(path)?;
    let rows = match edit::value_at_editor(&open.project, &editor.target, path) {
        Ok(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    Some(GridInfo {
        grid: binding.grid,
        target: editor.target.clone(),
        rows,
        columns: binding.columns.clone(),
        item_fields: binding.item_fields.clone(),
        fixed_len: binding.fixed_len,
        schema_table: binding.schema_table.clone(),
    })
}

fn project_clone(app: &App) -> Option<std::sync::Arc<Project>> {
    app.open.as_ref().map(|open| open.project.clone())
}

fn selected_rows_columns(
    ui: &Ui<Msg>,
    grid: Handle<Grid<Msg>>,
) -> Option<((usize, usize), (usize, usize))> {
    let ((r0, c0), (r1, c1)) = ui[grid].selection()?;
    Some(((r0.min(r1), c0.min(c1)), (r0.max(r1), c0.max(c1))))
}

fn select_block(
    app: &App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    path: &FieldPath,
    start: (usize, usize),
    end: (usize, usize),
) {
    let grid = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(path))
        .map(|grid| grid.grid);
    if let Some(grid) = grid {
        ui[grid].select_range(start, end);
        ui.focus(grid);
    }
}

fn refresh_after_row_command(app: &mut App, ui: &mut Ui<Msg>, doc: &DocKey, path: &FieldPath) {
    app.clear_grid_errors_for(doc, path);
    app.refresh_fields_for_doc(ui, doc);
    app.refresh_grid_for_doc(ui, doc, path);
    app.refresh_after_selection(ui, doc);
    app.refresh_commands(ui);
}

fn report(app: &mut App, ui: &mut Ui<Msg>, message: String) {
    status::set_message(ui, app.status, message);
}

/// Moves focus to the grid cell and opens the reference picker when the cell
/// is a reference column.
fn focus_new_row(
    app: &mut App,
    ui: &mut Ui<Msg>,
    grid: Handle<Grid<Msg>>,
    columns: &[GridColumnSpec],
    doc: &DocKey,
    path: &FieldPath,
    row: usize,
) {
    ui[grid].set_selected(Some((row, 0)));
    ui.focus(grid);
    app.refresh_after_selection(ui, doc);
    app.refresh_commands(ui);
    if columns
        .first()
        .is_some_and(|column| column.reference && column.computed.is_none())
    {
        open_grid_picker_for_cell(app, ui, doc, path, row, 0);
    }
}

fn open_grid_picker_for_cell(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    path: &FieldPath,
    row: usize,
    col: usize,
) {
    let Some(anchor) = grid_cell_anchor(app, ui, doc, path, row, col) else {
        return;
    };
    app.handle_ref_message(
        ui,
        RefMsg::OpenGridPicker {
            doc: doc.clone(),
            path: path.clone(),
            row,
            col,
            anchor,
            filter: None,
        },
    );
}

fn grid_cell_anchor(
    app: &App,
    ui: &Ui<Msg>,
    doc: &DocKey,
    path: &FieldPath,
    row: usize,
    col: usize,
) -> Option<Rect> {
    let grid = app
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(path))
        .map(|grid| grid.grid)?;
    let widget = ui.widget_rect(grid)?;
    let origin = ui.form_client_origin(app.form)?;
    let cell = ui[grid].cell_bounds(row, col)?;
    Some(Rect::new(
        widget.x - origin.x + cell.x,
        widget.y - origin.y + cell.y,
        cell.width,
        cell.height,
    ))
}

/// Appends one default row (the Add button or an entry-mode append). Focuses
/// the new row's first cell and opens its picker when it is a reference.
pub(crate) fn handle_add_row(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    keyboard: bool,
) {
    if keyboard {
        finish_pending_row(app, ui);
    } else {
        cancel_pending_row(app, ui);
    }
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    if info.fixed_len.is_some() {
        report(app, ui, "Fixed lists cannot add rows".to_owned());
        return;
    }
    let Some(project) = project_clone(app) else {
        return;
    };
    let value = match edit::default_list_item_editor(&project, &info.target, &path) {
        Ok(value) => value,
        Err(error) => {
            report(app, ui, format!("Edit failed: {error}"));
            return;
        }
    };
    let row = info.rows.len();
    let command = Command::InsertListItem {
        target: info.target.clone(),
        path: path.clone(),
        index: row,
        value: value.clone(),
    };
    match app.execute_command(ui, &doc, command, false) {
        Ok(()) => {
            refresh_after_row_command(app, ui, &doc, &path);
            if keyboard {
                app.pending_new_row = Some(PendingGridRow {
                    doc: doc.clone(),
                    path: path.clone(),
                    row,
                    default: value,
                });
            }
            focus_new_row(app, ui, info.grid, &info.columns, &doc, &path, row);
            report(app, ui, "Added a row".to_owned());
        }
        Err(message) => report(app, ui, message),
    }
}

/// Removes rows `r0..=r1` in one undo step and selects the nearest remaining
/// row.
pub(crate) fn delete_rows(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    path: &FieldPath,
    r0: usize,
    r1: usize,
) -> bool {
    let Some(info) = grid_info(app, doc, path) else {
        return false;
    };
    if info.fixed_len.is_some() {
        report(app, ui, "Fixed lists cannot remove rows".to_owned());
        return false;
    }
    if info.rows.is_empty() || r0 >= info.rows.len() {
        report(app, ui, "Select a row to remove".to_owned());
        return false;
    }
    let r1 = r1.min(info.rows.len() - 1);
    let cols = selected_rows_columns(ui, info.grid)
        .map(|((_, c0), (_, c1))| (c0, c1))
        .unwrap_or((0, 0));
    let mut commands = Vec::new();
    for index in (r0..=r1).rev() {
        let Some(value) = info.rows.get(index).cloned() else {
            continue;
        };
        commands.push(Command::RemoveListItem {
            target: info.target.clone(),
            path: path.clone(),
            index,
            value,
        });
    }
    if commands.is_empty() {
        return false;
    }
    let count = commands.len();
    let command = if commands.len() == 1 {
        commands.remove(0)
    } else {
        Command::Composite(commands)
    };
    match app.execute_command(ui, doc, command, false) {
        Ok(()) => {
            refresh_after_row_command(app, ui, doc, path);
            let remaining = info.rows.len() - count;
            if remaining > 0 {
                let row = r0.min(remaining - 1);
                select_block(app, ui, doc, path, (row, cols.0), (row, cols.1));
            }
            app.refresh_after_selection(ui, doc);
            report(
                app,
                ui,
                format!("Deleted {count} row{}", if count == 1 { "" } else { "s" }),
            );
            true
        }
        Err(message) => {
            report(app, ui, message);
            false
        }
    }
}

/// Removes the grid's selected rows using the whole row selection.
pub(crate) fn handle_remove_row(app: &mut App, ui: &mut Ui<Msg>, doc: DocKey, path: FieldPath) {
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    let Some(((r0, _), (r1, _))) = selected_rows_columns(ui, info.grid) else {
        report(app, ui, "Select a row to remove".to_owned());
        return;
    };
    delete_rows(app, ui, &doc, &path, r0, r1);
}

/// Moves the selected block one row up or down as one undo step, keeping the
/// whole block selected.
pub(crate) fn handle_move_row(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    delta: i32,
) {
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    let Some(((r0, c0), (r1, c1))) = selected_rows_columns(ui, info.grid) else {
        report(app, ui, "Select a row to move".to_owned());
        return;
    };
    let len = info.rows.len();
    if len == 0 {
        return;
    }
    let (from, to, new_start, new_end) = if delta < 0 {
        if r0 == 0 {
            report(app, ui, "Cannot move the row further".to_owned());
            return;
        }
        (r0 - 1, r1, r0 - 1, r1 - 1)
    } else {
        if r1 + 1 >= len {
            report(app, ui, "Cannot move the row further".to_owned());
            return;
        }
        (r1 + 1, r0, r0 + 1, r1 + 1)
    };
    let command = Command::MoveListItem {
        target: info.target.clone(),
        path: path.clone(),
        from,
        to,
    };
    match app.execute_command(ui, &doc, command, false) {
        Ok(()) => {
            refresh_after_row_command(app, ui, &doc, &path);
            select_block(app, ui, &doc, &path, (new_start, c0), (new_end, c1));
            app.refresh_after_selection(ui, &doc);
            report(app, ui, "Moved the selected rows".to_owned());
        }
        Err(message) => report(app, ui, message),
    }
}

/// Duplicates every selected row after the selection in one undo step.
pub(crate) fn handle_duplicate_rows(app: &mut App, ui: &mut Ui<Msg>, doc: DocKey, path: FieldPath) {
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    if info.fixed_len.is_some() {
        report(app, ui, "Fixed lists cannot duplicate rows".to_owned());
        return;
    }
    let Some(((r0, c0), (r1, c1))) = selected_rows_columns(ui, info.grid) else {
        report(app, ui, "Select a row to duplicate".to_owned());
        return;
    };
    let Some(selected) = info.rows.get(r0..=r1) else {
        return;
    };
    if selected.is_empty() {
        return;
    }
    let insert_at = r1 + 1;
    let mut commands = Vec::with_capacity(selected.len());
    for value in selected.iter().rev() {
        commands.push(Command::InsertListItem {
            target: info.target.clone(),
            path: path.clone(),
            index: insert_at,
            value: value.clone(),
        });
    }
    let count = commands.len();
    let command = if commands.len() == 1 {
        commands.remove(0)
    } else {
        Command::Composite(commands)
    };
    match app.execute_command(ui, &doc, command, false) {
        Ok(()) => {
            refresh_after_row_command(app, ui, &doc, &path);
            select_block(app, ui, &doc, &path, (r0, c0), (r1, c1));
            app.refresh_after_selection(ui, &doc);
            report(
                app,
                ui,
                format!(
                    "Duplicated {count} row{}",
                    if count == 1 { "" } else { "s" }
                ),
            );
        }
        Err(message) => report(app, ui, message),
    }
}

/// Inserts one blank default row above each selected row (or one row into an
/// empty grid), keeping the original selection selected after the new rows.
pub(crate) fn handle_insert_row(app: &mut App, ui: &mut Ui<Msg>, doc: DocKey, path: FieldPath) {
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    if info.fixed_len.is_some() {
        report(app, ui, "Fixed lists cannot insert rows".to_owned());
        return;
    }
    let Some(project) = project_clone(app) else {
        return;
    };
    let Some(default) = (match edit::default_list_item_editor(&project, &info.target, &path) {
        Ok(value) => Some(value),
        Err(error) => {
            report(app, ui, format!("Edit failed: {error}"));
            None
        }
    }) else {
        return;
    };
    let selection = selected_rows_columns(ui, info.grid);
    let (at, count, kept) = match selection {
        Some(((r0, c0), (r1, c1))) => {
            let count = r1 - r0 + 1;
            (r0, count, Some((r0 + count, c0, r1 + count, c1)))
        }
        None => (0, 1, None),
    };
    let mut commands = Vec::with_capacity(count);
    for _ in 0..count {
        commands.push(Command::InsertListItem {
            target: info.target.clone(),
            path: path.clone(),
            index: at,
            value: default.clone(),
        });
    }
    let command = if commands.len() == 1 {
        commands.remove(0)
    } else {
        Command::Composite(commands)
    };
    match app.execute_command(ui, &doc, command, false) {
        Ok(()) => {
            refresh_after_row_command(app, ui, &doc, &path);
            if let Some((r0, c0, r1, c1)) = kept {
                select_block(app, ui, &doc, &path, (r0, c0), (r1, c1));
            } else {
                select_block(app, ui, &doc, &path, (at, 0), (at, 0));
            }
            app.refresh_after_selection(ui, &doc);
            report(
                app,
                ui,
                format!("Inserted {count} row{}", if count == 1 { "" } else { "s" }),
            );
        }
        Err(message) => report(app, ui, message),
    }
}

/// Whether the keyboard-added row is still exactly its default value.
fn pending_row_untouched(app: &App, pending: &PendingGridRow) -> Option<(usize, Value)> {
    let open = app.open.as_ref()?;
    let document = app
        .documents
        .iter()
        .position(|document| document.key == pending.doc)?;
    let editor = app.documents[document].editor.as_ref()?;
    let value = edit::value_at_editor(
        &open.project,
        &editor.target,
        &pending.path.index(pending.row),
    )
    .ok()?;
    Some((document, value))
}

/// Drops the pending keyboard-added row if it is still untouched.
pub(crate) fn finish_pending_row(app: &mut App, ui: &mut Ui<Msg>) {
    finish_pending_row_keeping(app, ui, None);
}

/// Drops a pending keyboard-added row unless the user is still on it.
pub(crate) fn finish_pending_row_keeping(
    app: &mut App,
    ui: &mut Ui<Msg>,
    keep: Option<(&DocKey, &FieldPath, Option<usize>)>,
) {
    let Some(pending) = app.pending_new_row.clone() else {
        return;
    };
    if keep.is_some_and(|(doc, path, row)| {
        doc == &pending.doc && path == &pending.path && row.is_none_or(|row| row == pending.row)
    }) {
        return;
    }
    app.pending_new_row = None;
    let row_has_error = app
        .documents
        .iter()
        .find(|document| document.key == pending.doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&pending.path))
        .is_some_and(|grid| {
            grid.errors
                .borrow()
                .keys()
                .any(|(row, _)| *row == pending.row)
        });
    if row_has_error {
        return;
    }
    let Some((document_index, value)) = pending_row_untouched(app, &pending) else {
        return;
    };
    if value != pending.default {
        return;
    }
    let Some(editor) = app.documents[document_index].editor.as_ref() else {
        return;
    };
    let target = editor.target.clone();
    let last_is_pending_insert = app.documents[document_index]
        .undo
        .undo_command()
        .is_some_and(|command| match command {
            Command::InsertListItem {
                target: insert_target,
                path,
                index,
                value,
            } => {
                *insert_target == target
                    && path == &pending.path
                    && *index == pending.row
                    && value == &pending.default
            }
            _ => false,
        });
    if !last_is_pending_insert || !app.undo_and_drop_last_document_command(ui, document_index) {
        return;
    }
    app.clear_grid_errors_for(&pending.doc, &pending.path);
    app.refresh_fields_for_doc(ui, &pending.doc);
    app.refresh_grid_for_doc(ui, &pending.doc, &pending.path);
    app.refresh_after_selection(ui, &pending.doc);
    app.refresh_commands(ui);
}

/// Leaves a pending keyboard row alone when the selection moved within the
/// same row; otherwise drops it when untouched.
pub(crate) fn finish_pending_row_for_selection(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    path: &FieldPath,
    row: usize,
) {
    finish_pending_row_keeping(app, ui, Some((doc, path, Some(row))));
}

/// Focus left a control: drop a pending keyboard row if the grid lost focus.
pub(crate) fn finish_pending_row_on_focus(app: &mut App, ui: &mut Ui<Msg>, new: Option<WidgetId>) {
    let Some(pending) = app.pending_new_row.clone() else {
        return;
    };
    let grid = app
        .documents
        .iter()
        .find(|document| document.key == pending.doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&pending.path))
        .map(|grid| grid.grid);
    // The reference picker opened by the new row is still part of filling it in. Focus
    // messages are queued, so look at where the focus is now, not only at the message.
    if ui.contains_focus(app.ref_ui.picker.pick_list()) {
        return;
    }
    if grid.is_some_and(|grid| new == Some(grid.id()) || ui.focused() == Some(grid.id())) {
        return;
    }
    finish_pending_row(app, ui);
}

/// A row command or paste without keyboard cleanup: the row now has user
/// intent, so simply forget the pending marker.
pub(crate) fn cancel_pending_row(app: &mut App, _ui: &mut Ui<Msg>) {
    if app.grid_paste_dialog.is_some() {
        return;
    }
    app.pending_new_row = None;
}

/// Esc in an entry-mode grid: restore an invalid cell and clear its error, or
/// leave the grid for the next control.
pub(crate) fn handle_grid_escape(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    row: usize,
    col: usize,
) {
    let has_error = app
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&path))
        .is_some_and(|grid| grid.errors.borrow().contains_key(&(row, col)));
    if has_error {
        app.clear_grid_cell_error_for(&doc, &path, row, col);
        app.refresh_grid_for_doc(ui, &doc, &path);
        app.refresh_after_selection(ui, &doc);
        report(app, ui, "Restored the stored value".to_owned());
        return;
    }
    finish_pending_row(app, ui);
    app.refresh_commands(ui);
    if !ui.focus_next() {
        // A single-control scope cannot move; leave focus on the grid rather
        // than panicking or looping.
        if let Some(grid) = app
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&path))
            .map(|grid| grid.grid)
        {
            ui.focus(grid);
        }
    }
}

/// The user finished dragging a record grid column: remember the width per
/// table and list path plus column, and apply it to other open tabs of the
/// same table.
pub(crate) fn handle_column_resized(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    col: usize,
    width: i32,
) {
    let Some(project_key) = app.current_project_key.clone() else {
        return;
    };
    let Some((table, column_key)) = app
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&path))
        .and_then(|grid| {
            let spec = grid.columns.get(col)?;
            Some((grid.schema_table.clone(), grid_column_key(&grid.path, spec)))
        })
    else {
        return;
    };
    for document in &mut app.documents {
        let Some(editor) = document.editor.as_ref() else {
            continue;
        };
        for grid in editor.grids.values() {
            if grid.schema_table != table {
                continue;
            }
            for (index, spec) in grid.columns.iter().enumerate() {
                if grid_column_key(&grid.path, spec) == column_key {
                    grid.user_widths.borrow_mut().insert(column_key.clone());
                    ui[grid.grid].set_column_width(index, width);
                }
            }
        }
    }
    app.settings
        .set_grid_column_width(&project_key, &table, &column_key, width);
    app.save_settings(ui);
}

/// A divider double-click gives the column back to autosize and forgets the
/// remembered width for every open tab of the table.
pub(crate) fn handle_column_autosize(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    col: usize,
) {
    let Some(project_key) = app.current_project_key.clone() else {
        return;
    };
    let Some((table, column_key)) = app
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&path))
        .and_then(|grid| {
            let spec = grid.columns.get(col)?;
            Some((grid.schema_table.clone(), grid_column_key(&grid.path, spec)))
        })
    else {
        return;
    };
    app.settings
        .remove_grid_column_width(&project_key, &table, &column_key);
    let mut touched = Vec::new();
    for document in &mut app.documents {
        let key = document.key.clone();
        let Some(editor) = document.editor.as_mut() else {
            continue;
        };
        let mut changed = false;
        for grid in editor.grids.values() {
            if grid.schema_table != table {
                continue;
            }
            for spec in &grid.columns {
                if grid_column_key(&grid.path, spec) == column_key {
                    grid.user_widths.borrow_mut().remove(&column_key);
                    changed = true;
                }
            }
        }
        if changed {
            touched.push(key);
        }
    }
    for key in touched {
        app.refresh_fields_for_doc(ui, &key);
    }
    app.refresh_after_selection(ui, &doc);
    app.save_settings(ui);
}

/// Opens the reference picker for a cell (context menu Pick).
pub(crate) fn handle_grid_pick(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    row: usize,
    col: usize,
) {
    open_grid_picker_for_cell(app, ui, &doc, &path, row, col);
}

fn column_target_table(
    schema: Option<&Schema>,
    info: &GridInfo,
    spec: &GridColumnSpec,
    row: usize,
) -> Option<String> {
    if spec.field.is_some() {
        info.rows.get(row).and_then(|row_value| {
            grid_column_reference_table(schema, &info.item_fields, spec, row_value)
        })
    } else {
        spec.ref_table.clone()
    }
}

/// Opens the record a reference cell points at (context menu Open).
pub(crate) fn handle_grid_open(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    row: usize,
    col: usize,
) {
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    let Some(spec) = info.columns.get(col).cloned() else {
        return;
    };
    if !spec.reference {
        report(app, ui, "This cell is not a reference".to_owned());
        return;
    }
    let Some(project) = project_clone(app) else {
        return;
    };
    let schema = project.schema(&info.schema_table);
    let cell_path = spec.cell_path(&path, row);
    let table = if spec.field.is_some() {
        column_target_table(schema, &info, &spec, row).or_else(|| {
            edit::reference_info(&project, &info.target, &cell_path)
                .ok()
                .flatten()
                .and_then(|info| info.table)
        })
    } else {
        spec.ref_table.clone()
    };
    let Some(table) = table else {
        report(
            app,
            ui,
            crate::display::no_reference_target_message(&project, &info.target, &cell_path),
        );
        return;
    };
    let value = edit::value_at_editor(&project, &info.target, &cell_path)
        .unwrap_or(Value::Ref(RefValue::None));
    let key = match &value {
        Value::Ref(RefValue::Key(key)) => Some(key.clone()),
        Value::Ref(RefValue::Dangling(id)) => project
            .lock
            .table(&table)
            .and_then(|lock| lock.key_of(*id))
            .cloned(),
        Value::Int(id) if *id > 0 => u32::try_from(*id)
            .ok()
            .and_then(|id| project.lock.table(&table).and_then(|lock| lock.key_of(id)))
            .cloned(),
        _ => None,
    };
    match key {
        Some(key) => app.open_record_ref(ui, &table, &key),
        None => report(app, ui, "No reference set".to_owned()),
    }
}

/// Finds the record grid under a right-click point in the active record
/// editor, selects that cell (keeping a selection the click is inside of) and
/// opens the unified menu. Returns whether a grid took the click.
pub(crate) fn grid_context_menu(app: &mut App, ui: &mut Ui<Msg>, point: Point) -> bool {
    if app.open.is_none() {
        return false;
    }
    let active = ui[app.dock].active_document_id().map(str::to_owned);
    let index = app.documents.iter().position(|document| {
        document.open
            && document.editor.is_some()
            && active
                .as_deref()
                .is_some_and(|id| document.key.panel_id() == id)
    });
    let Some(index) = index else {
        return false;
    };
    let Some(origin) = ui.form_client_origin(app.form) else {
        return false;
    };
    let doc_key = app.documents[index].key.clone();
    let Some(editor) = app.documents[index].editor.as_ref() else {
        return false;
    };
    let font = ui.font().cloned();
    let metrics = ui.theme_metrics();
    let mut found = None;
    for (path, grid) in &editor.grids {
        let Some(rect) = ui.widget_rect(grid.grid) else {
            continue;
        };
        let rect = rect.translate(Point::new(-origin.x, -origin.y));
        if !rect.contains(point) {
            continue;
        }
        let local = Point::new(point.x - rect.x, point.y - rect.y);
        let cell = ui[grid.grid]
            .hit_test(local, font.as_ref(), &metrics)
            .or_else(|| {
                ui[grid.grid]
                    .selection()
                    .map(|((row, col), _)| (row, col))
                    .or_else(|| ui[grid.grid].caret())
                    .or(Some((0, 0)))
            });
        if let Some((row, col)) = cell {
            found = Some((path.clone(), row, col, local));
            break;
        }
    }
    let Some((path, row, col, local)) = found else {
        return false;
    };
    show_grid_menu(app, ui, doc_key, path, row, col, local);
    true
}

/// The one right-click menu for record grids. Keeps any existing multi-row
/// selection when the click lands inside it, and puts the coordinate entries
/// last.
pub(crate) fn show_grid_menu(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    row: usize,
    col: usize,
    point: Point,
) {
    let Some(info) = grid_info(app, &doc, &path) else {
        return;
    };
    let inside = ui[info.grid].selection().is_some_and(|((r0, _), (r1, _))| {
        let lo = r0.min(r1);
        let hi = r0.max(r1);
        row >= lo && row <= hi
    });
    if !inside {
        ui[info.grid].set_selected(Some((row, col)));
    }
    ui.focus(info.grid);
    app.refresh_after_selection(ui, &doc);
    app.refresh_commands(ui);

    let Some(spec) = info.columns.get(col) else {
        return;
    };
    let is_reference = spec.reference && spec.computed.is_none();
    let has_selection = ui[info.grid].selection().is_some();
    let fixed = info.fixed_len.is_some();
    let can_pick = has_selection && is_reference;
    let selection_rows = ui[info.grid]
        .selection()
        .map(|((r0, _), (r1, _))| (r0.min(r1), r0.max(r1)));
    let can_move_up = selection_rows.is_some_and(|(r0, _)| r0 > 0);
    let can_move_down = selection_rows.is_some_and(|(_, r1)| r1 + 1 < info.rows.len());

    let mut menu = Menu::new()
        .item(
            MenuItem::new("&Pick\u{2026}")
                .with_shortcut(Shortcut::new(BevelKey::F(2), Modifiers::NONE))
                .enabled(can_pick)
                .on_click(Msg::Editor(EditorMsg::GridPick {
                    doc: doc.clone(),
                    path: path.clone(),
                    row,
                    col,
                })),
        )
        .item(
            MenuItem::new("&Open")
                .with_shortcut(Shortcut::new(BevelKey::F(12), Modifiers::NONE))
                .enabled(can_pick)
                .on_click(Msg::Editor(EditorMsg::GridOpen {
                    doc: doc.clone(),
                    path: path.clone(),
                    row,
                    col,
                })),
        )
        .item(
            MenuItem::new("&Duplicate")
                .with_shortcut(Shortcut::command('d'))
                .enabled(has_selection && !fixed)
                .on_click(Msg::Editor(EditorMsg::DuplicateRow {
                    doc: doc.clone(),
                    path: path.clone(),
                })),
        )
        .item(
            MenuItem::new("&Insert")
                .with_shortcut(Shortcut::new(BevelKey::Insert, Modifiers::NONE))
                .enabled(!fixed)
                .on_click(Msg::Editor(EditorMsg::InsertRow {
                    doc: doc.clone(),
                    path: path.clone(),
                })),
        )
        .item(
            MenuItem::new("Move &Up")
                .with_shortcut(Shortcut::new(BevelKey::Up, Modifiers::ALT))
                .enabled(can_move_up)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc.clone(),
                    path: path.clone(),
                    delta: -1,
                })),
        )
        .item(
            MenuItem::new("Move &Down")
                .with_shortcut(Shortcut::new(BevelKey::Down, Modifiers::ALT))
                .enabled(can_move_down)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc.clone(),
                    path: path.clone(),
                    delta: 1,
                })),
        )
        .separator()
        .item(
            MenuItem::new("Cu&t")
                .with_shortcut(Shortcut::command('x'))
                .enabled(has_selection && !fixed)
                .on_click(Msg::Menu(crate::msg::MenuMsg::Cut)),
        )
        .item(
            MenuItem::new("&Copy")
                .with_shortcut(Shortcut::command('c'))
                .enabled(has_selection)
                .on_click(Msg::Menu(crate::msg::MenuMsg::Copy)),
        )
        .item(
            MenuItem::new("&Paste")
                .with_shortcut(Shortcut::command('v'))
                .enabled(!ui.clipboard_text().is_empty())
                .on_click(Msg::Menu(crate::msg::MenuMsg::Paste)),
        )
        .item(
            MenuItem::new("&Delete")
                .with_shortcut(Shortcut::new(BevelKey::Delete, Modifiers::NONE))
                .enabled(has_selection && !fixed)
                .on_click(Msg::Menu(crate::msg::MenuMsg::Delete)),
        );
    let coordinate_items = app
        .open
        .as_ref()
        .and_then(|open| {
            app.documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .map(|editor| {
                    coord_picker::grid_coordinate_items(&open.project, editor, &doc, &path, row)
                })
        })
        .unwrap_or_default();
    if !coordinate_items.is_empty() {
        menu = menu.separator();
        for item in coordinate_items {
            menu = menu.item(item);
        }
    }
    let Some(rect) = ui.widget_rect(info.grid) else {
        return;
    };
    let Some(origin) = ui.form_client_origin(app.form) else {
        return;
    };
    let client_point = Point::new(rect.x - origin.x + point.x, rect.y - origin.y + point.y);
    ui.popup_menu(app.form, menu, client_point);
}

// ---------------------------------------------------------------------------
// Clipboard: tab-separated cells, reference matching and the review dialog
// ---------------------------------------------------------------------------

/// Maximum characters accepted from one paste; larger blocks are refused with
/// a plain message instead of building thousands of edge commands.
const MAX_PASTE_BYTES: usize = 1_000_000;
const MAX_PASTE_ROWS: usize = 1_000;
const MAX_PASTE_CELLS: usize = 50_000;

#[derive(Debug, Clone)]
struct PasteSlot {
    row: usize,
    /// Full path for an existing row update (also used to resolve the schema
    /// field for new rows).
    field_path: FieldPath,
    /// Relative path inside the row value (empty replaces a primitive row,
    /// `[Field(name)]` a struct field, or a slot path a nested slot field).
    row_path: Vec<RowPathStep>,
    /// The empty value written when a reference is left empty.
    empty: Value,
}

#[derive(Debug, Clone)]
enum PasteIssueKind {
    Reference { choices: Vec<(Value, String)> },
    BadValue { reason: String },
}

#[derive(Debug, Clone)]
pub(crate) struct PasteIssue {
    row: usize,
    column_label: String,
    text: String,
    slot: PasteSlot,
    kind: PasteIssueKind,
}

#[derive(Debug, Clone)]
pub(crate) struct GridPastePlan {
    target: RecordRef,
    path: FieldPath,
    start_row: usize,
    start_col: usize,
    end_row: usize,
    end_col: usize,
    existing_len: usize,
    new_rows: Vec<Value>,
    updates: BTreeMap<FieldPath, Value>,
    skipped: BTreeSet<String>,
    issues: Vec<PasteIssue>,
    cells: Vec<Vec<String>>,
}

impl GridPastePlan {
    fn assign(&mut self, slot: &PasteSlot, value: Value) {
        if slot.row < self.existing_len {
            self.updates.insert(slot.field_path.clone(), value);
            return;
        }
        let Some(index) = slot.row.checked_sub(self.existing_len) else {
            return;
        };
        let Some(new_row) = self.new_rows.get_mut(index) else {
            return;
        };
        set_row_value_at(new_row, &slot.row_path, value);
    }
}

fn assign_plan_value(
    plan: &mut GridPastePlan,
    working_rows: &mut [Value],
    slot: &PasteSlot,
    value: Value,
) {
    if let Some(working) = working_rows.get_mut(slot.row) {
        set_row_value_at(working, &slot.row_path, value.clone());
    }
    plan.assign(slot, value);
}

fn parse_unquoted_field(chars: &[char], start: usize) -> (String, usize) {
    let mut i = start;
    let mut out = String::new();
    while i < chars.len() && chars[i] != '\t' && chars[i] != '\n' {
        out.push(chars[i]);
        i += 1;
    }
    (out, i)
}

/// Reads spreadsheet TSV, including cells quoted because they hold line breaks,
/// tabs or `"`. A field that starts with a quote but is not a well-formed
/// quoted cell stays exactly as written.
fn parse_paste_grid(text: &str) -> Result<Vec<Vec<String>>, String> {
    if text.len() > MAX_PASTE_BYTES {
        return Err("The pasted text is too large to paste. Copy a smaller block.".to_owned());
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    if body.is_empty() {
        return Ok(Vec::new());
    }
    let chars: Vec<char> = body.chars().collect();
    let n = chars.len();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut i = 0usize;
    loop {
        let (field, next) = if i < n && chars[i] == '"' {
            let mut j = i + 1;
            let mut content = String::new();
            let mut valid = None;
            let mut has_tab_or_break = false;
            while j < n {
                if chars[j] == '"' {
                    if j + 1 < n && chars[j + 1] == '"' {
                        content.push('"');
                        j += 2;
                        continue;
                    }
                    if has_tab_or_break && (j + 1 == n || matches!(chars[j + 1], '\t' | '\n')) {
                        valid = Some(j + 1);
                    }
                    break;
                }
                if matches!(chars[j], '\t' | '\n') {
                    has_tab_or_break = true;
                }
                content.push(chars[j]);
                j += 1;
            }
            match valid {
                Some(end) => (content, end),
                None => parse_unquoted_field(&chars, i),
            }
        } else {
            parse_unquoted_field(&chars, i)
        };
        row.push(field);
        if next >= n {
            rows.push(row);
            break;
        }
        if chars[next] == '\t' {
            i = next + 1;
            if i == n {
                row.push(String::new());
                rows.push(row);
                break;
            }
        } else {
            rows.push(row);
            row = Vec::new();
            i = next + 1;
            if i == n {
                break;
            }
        }
    }
    if rows.len() > MAX_PASTE_ROWS {
        return Err("The pasted text has too many rows to paste at once.".to_owned());
    }
    let cells: usize = rows.iter().map(Vec::len).sum();
    if cells > MAX_PASTE_CELLS {
        return Err("The pasted text has too many cells to paste at once.".to_owned());
    }
    Ok(rows)
}

/// A grid cell is a single line: tabs become spaces and line breaks disappear.
fn sanitize_pasted_text(text: &str) -> String {
    text.chars()
        .filter_map(|ch| match ch {
            '\t' => Some(' '),
            '\r' | '\n' => None,
            other => Some(other),
        })
        .collect()
}

fn entry_keys(project: &Project, table: &str) -> Vec<Key> {
    match table {
        "maps" => project.map_documents.keys().cloned().collect(),
        "quests" => project.quests.keys().cloned().collect(),
        _ => project
            .tables
            .get(table)
            .map(|records| records.keys().cloned().collect())
            .unwrap_or_default(),
    }
}

fn record_label(project: &Project, table: &str, key: &Key) -> String {
    crate::display::record_name(project, table, key)
}

#[derive(Debug, Clone)]
struct ReferenceEntry {
    key: Key,
    label: String,
}

/// Names of one target table built once per paste, with both the display name
/// and the raw key indexed case-insensitively for matching.
struct ReferenceChoices {
    entries: Vec<ReferenceEntry>,
    by_name: HashMap<String, Vec<usize>>,
    by_key: HashMap<String, Vec<usize>>,
}

impl ReferenceChoices {
    fn build(project: &Project, table: &str) -> Self {
        let keys = entry_keys(project, table);
        let labels = crate::display::record_choice_labels(project, table, &keys);
        let mut entries = Vec::with_capacity(labels.len());
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
        for (key, label) in labels {
            let name = record_label(project, table, &key);
            let index = entries.len();
            by_name.entry(name.to_lowercase()).or_default().push(index);
            by_key
                .entry(key.as_str().to_lowercase())
                .or_default()
                .push(index);
            entries.push(ReferenceEntry { key, label });
        }
        Self {
            entries,
            by_name,
            by_key,
        }
    }

    fn matches(&self, needle: &str) -> Vec<usize> {
        let needle = needle.to_lowercase();
        let mut found = BTreeSet::new();
        if let Some(indices) = self.by_name.get(&needle) {
            found.extend(indices.iter().copied());
        }
        if let Some(indices) = self.by_key.get(&needle) {
            found.extend(indices.iter().copied());
        }
        found.into_iter().collect()
    }

    fn all_indices(&self) -> Vec<usize> {
        (0..self.entries.len()).collect()
    }
}

fn reference_value_for_column(
    project: &Project,
    spec: &GridColumnSpec,
    table: &str,
    key: &Key,
) -> Value {
    if spec.field.is_none() {
        let id = project
            .lock
            .table(table)
            .and_then(|lock| lock.id_of(key))
            .map(i64::from)
            .unwrap_or(0);
        Value::Int(id)
    } else {
        Value::Ref(RefValue::Key(key.clone()))
    }
}

fn empty_value_for_column(spec: &GridColumnSpec) -> Value {
    if spec.field.is_none() {
        Value::Int(0)
    } else {
        Value::Ref(RefValue::None)
    }
}

fn cell_slot(spec: &GridColumnSpec, row: usize, field_path: FieldPath, empty: Value) -> PasteSlot {
    PasteSlot {
        row,
        field_path,
        row_path: spec.row_path.clone(),
        empty,
    }
}

fn parse_bool_text(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "y" | "1" | "on" | "checked" => Some(true),
        "false" | "no" | "n" | "0" | "off" => Some(false),
        _ => None,
    }
}

fn preview_cell_value(schema: Option<&Schema>, spec: &GridColumnSpec, text: &str) -> Option<Value> {
    match &spec.ty {
        FieldType::Int { .. } => text.trim().parse::<i64>().ok().map(Value::Int),
        FieldType::String { .. } => Some(Value::Str(sanitize_pasted_text(text))),
        FieldType::Bool => parse_bool_text(text).map(Value::Bool),
        FieldType::Enum { name } => {
            let schema = schema?;
            let resolved =
                crate::display::enum_variant_from_label(schema, name, text).or_else(|| {
                    schema
                        .enum_def(name)
                        .is_some_and(|definition| definition.values.contains_key(text.trim()))
                        .then(|| text.trim().to_owned())
                })?;
            Some(Value::Enum(resolved))
        }
        FieldType::List { .. } | FieldType::Struct(_) => None,
    }
}

fn value_at_row_steps<'a>(row: &'a Value, steps: &[RowPathStep]) -> Option<&'a Value> {
    let mut current = row;
    for step in steps {
        current = match step {
            RowPathStep::Field(name) => match current {
                Value::Struct(record) => record.get(name)?,
                _ => return None,
            },
            RowPathStep::Index(index) => match current {
                Value::List(items) => items.get(*index)?,
                _ => return None,
            },
        };
    }
    Some(current)
}

fn slot_amount_column(columns: &[GridColumnSpec], spec: &GridColumnSpec) -> Option<usize> {
    let slot = spec.slot.as_ref()?;
    columns.iter().position(|column| {
        column
            .slot
            .as_ref()
            .is_some_and(|candidate| candidate.prefix == slot.prefix && candidate.is_amount)
    })
}

/// Keeps a slot's amount column in step when its item column is picked or
/// cleared. Writes both as part of the same paste plan.
#[allow(clippy::too_many_arguments)]
fn couple_slot_amount_on_item_change(
    plan: &mut GridPastePlan,
    working_rows: &mut [Value],
    project: &Project,
    target: &RecordRef,
    list_path: &FieldPath,
    columns: &[GridColumnSpec],
    spec: &GridColumnSpec,
    target_row: usize,
    old_item: Option<&Value>,
    new_item: &Value,
    pasted_columns: &BTreeSet<usize>,
) {
    let Some(slot) = &spec.slot else {
        return;
    };
    if !slot.is_item {
        return;
    }
    let Some(amount_steps) = slot.amount_path() else {
        return;
    };
    if slot_amount_column(columns, spec).is_some_and(|col| pasted_columns.contains(&col)) {
        return;
    }
    let amount_path = path_for_row_steps(list_path, target_row, &amount_steps);
    let old_amount = working_rows
        .get(target_row)
        .and_then(|row| value_at_row_steps(row, &amount_steps))
        .and_then(|value| match value {
            Value::Int(amount) => Some(*amount),
            _ => None,
        })
        .or_else(|| {
            edit::value_at_editor(project, target, &amount_path)
                .ok()
                .and_then(|value| match value {
                    Value::Int(amount) => Some(amount),
                    _ => None,
                })
        })
        .unwrap_or(0);
    let (min, max) = slot_amount_bounds(slot);
    let Some(desired) = slot_amount_after_item_change(old_item, new_item, old_amount, min, max)
    else {
        return;
    };
    let amount_slot = PasteSlot {
        row: target_row,
        field_path: amount_path,
        row_path: amount_steps,
        empty: Value::Int(0),
    };
    assign_plan_value(plan, working_rows, &amount_slot, Value::Int(desired));
}

#[allow(clippy::too_many_arguments)]
fn prepare_grid_paste(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    schema_table: &str,
    columns: &[GridColumnSpec],
    item_fields: &[Field],
    fixed_len: Option<usize>,
    current_rows: &[Value],
    start_row: usize,
    start_col: usize,
    text: &str,
    copied_references: Option<&[Vec<Option<crate::app::CopiedReference>>]>,
) -> Result<GridPastePlan, String> {
    let parsed = parse_paste_grid(text)?;
    if parsed.is_empty() {
        return Ok(GridPastePlan {
            target: target.clone(),
            path: path.clone(),
            start_row,
            start_col,
            end_row: start_row,
            end_col: start_col,
            existing_len: current_rows.len(),
            new_rows: Vec::new(),
            updates: BTreeMap::new(),
            skipped: BTreeSet::new(),
            issues: Vec::new(),
            cells: parsed,
        });
    }
    let width = parsed.iter().map(Vec::len).max().unwrap_or(0);
    if columns.is_empty() || start_col + width > columns.len() {
        return Err("The pasted block has more columns than this grid.".to_owned());
    }
    let existing_len = current_rows.len();
    let desired_len = (start_row + parsed.len()).max(existing_len);
    if let Some(max) = fixed_len
        && desired_len > max
    {
        return Err("The pasted block does not fit in this fixed list.".to_owned());
    }
    let add_rows = desired_len - existing_len;
    let mut default_row: Option<Value> = None;
    let mut new_rows = Vec::with_capacity(add_rows);
    for _ in 0..add_rows {
        let value = if let Some(value) = &default_row {
            value.clone()
        } else {
            let value = edit::default_list_item_editor(project, target, path)
                .map_err(|error| format!("Edit failed: {error}"))?;
            default_row = Some(value.clone());
            value
        };
        new_rows.push(value);
    }
    let mut working_rows = current_rows.to_vec();
    working_rows.extend(new_rows.iter().cloned());
    let mut plan = GridPastePlan {
        target: target.clone(),
        path: path.clone(),
        start_row,
        start_col,
        end_row: start_row + parsed.len().saturating_sub(1),
        end_col: start_col + width.saturating_sub(1),
        existing_len,
        new_rows,
        updates: BTreeMap::new(),
        skipped: BTreeSet::new(),
        issues: Vec::new(),
        cells: parsed.clone(),
    };
    let schema = project.schema(schema_table);
    let mut ref_cache: HashMap<String, ReferenceChoices> = HashMap::new();
    for (paste_row, row_cells) in parsed.iter().enumerate() {
        let target_row = start_row + paste_row;
        // Seed plain fields first so a reference whose target depends on another
        // field in this row sees the pasted value, whatever the column order.
        if let Some(working) = working_rows.get_mut(target_row) {
            for (paste_col, cell_text) in row_cells.iter().enumerate() {
                let col = start_col + paste_col;
                let Some(spec) = columns.get(col) else {
                    continue;
                };
                if spec.computed.is_some() || spec.reference || cell_text.is_empty() {
                    continue;
                }
                let Some(value) = preview_cell_value(schema, spec, cell_text) else {
                    continue;
                };
                set_row_value_at(working, &spec.row_path, value);
            }
        }
        let stored_present: BTreeSet<String> = row_cells
            .iter()
            .enumerate()
            .filter_map(|(paste_col, cell_text)| {
                if cell_text.is_empty() {
                    return None;
                }
                let spec = columns.get(start_col + paste_col)?;
                if spec.computed.is_some() {
                    return None;
                }
                spec.field.as_ref().map(|field| field.name.clone())
            })
            .collect();
        let pasted_columns: BTreeSet<usize> = row_cells
            .iter()
            .enumerate()
            .filter(|(_, text)| !text.is_empty())
            .map(|(paste_col, _)| start_col + paste_col)
            .collect();
        for (paste_col, text) in row_cells.iter().enumerate() {
            let col = start_col + paste_col;
            let spec = &columns[col];
            let column_label = spec.label.clone();
            let field_path = spec.cell_path(path, target_row);
            let slot = cell_slot(
                spec,
                target_row,
                field_path.clone(),
                empty_value_for_column(spec),
            );
            if text.is_empty() {
                if let Some(slot_info) = &spec.slot {
                    if slot_info.is_item {
                        let old_item = working_rows
                            .get(target_row)
                            .and_then(|row| value_at_row_steps(row, &spec.row_path))
                            .cloned();
                        let new_item = slot.empty.clone();
                        if old_item
                            .as_ref()
                            .is_some_and(|value| !reference_value_is_empty(value))
                        {
                            assign_plan_value(
                                &mut plan,
                                &mut working_rows,
                                &slot,
                                new_item.clone(),
                            );
                        }
                        if !slot_amount_column(columns, spec)
                            .is_some_and(|col| pasted_columns.contains(&col))
                            && let Some(amount_steps) = slot_info.amount_path()
                        {
                            let amount_path = path_for_row_steps(path, target_row, &amount_steps);
                            let old_amount = working_rows
                                .get(target_row)
                                .and_then(|row| value_at_row_steps(row, &amount_steps))
                                .and_then(|value| match value {
                                    Value::Int(amount) => Some(*amount),
                                    _ => None,
                                })
                                .or_else(|| {
                                    edit::value_at_editor(project, target, &amount_path)
                                        .ok()
                                        .and_then(|value| match value {
                                            Value::Int(amount) => Some(amount),
                                            _ => None,
                                        })
                                })
                                .unwrap_or(0);
                            let (min, max) = slot_amount_bounds(slot_info);
                            if let Some(desired) = slot_amount_after_item_change(
                                old_item.as_ref(),
                                &new_item,
                                old_amount,
                                min,
                                max,
                            ) {
                                let amount_slot = PasteSlot {
                                    row: target_row,
                                    field_path: amount_path,
                                    row_path: amount_steps,
                                    empty: Value::Int(0),
                                };
                                assign_plan_value(
                                    &mut plan,
                                    &mut working_rows,
                                    &amount_slot,
                                    Value::Int(desired),
                                );
                            }
                        }
                    } else if slot_info.is_amount {
                        let old = working_rows
                            .get(target_row)
                            .and_then(|row| value_at_row_steps(row, &spec.row_path))
                            .cloned();
                        if old.is_some() && old != Some(Value::Int(0)) {
                            assign_plan_value(&mut plan, &mut working_rows, &slot, Value::Int(0));
                        }
                    }
                    continue;
                }
                if spec.computed.is_none()
                    && !spec.reference
                    && matches!(spec.ty, FieldType::String { .. })
                {
                    let slot = cell_slot(
                        spec,
                        target_row,
                        field_path.clone(),
                        Value::Str(String::new()),
                    );
                    assign_plan_value(
                        &mut plan,
                        &mut working_rows,
                        &slot,
                        Value::Str(String::new()),
                    );
                }
                continue;
            }
            if let Some(computed) = &spec.computed {
                if let ComputedColumn::DropRatePercent { field } = computed {
                    if stored_present.contains(field) {
                        continue;
                    }
                    let rate_slot = PasteSlot {
                        row: target_row,
                        field_path: path.index(target_row).field(field),
                        row_path: vec![RowPathStep::Field(field.clone())],
                        empty: Value::Int(0),
                    };
                    match eostudio_core::drops::parse_percent_text(text) {
                        Ok(rate) => {
                            assign_plan_value(
                                &mut plan,
                                &mut working_rows,
                                &rate_slot,
                                Value::Int(rate),
                            );
                        }
                        Err(reason) => {
                            plan.issues.push(PasteIssue {
                                row: target_row,
                                column_label,
                                text: text.clone(),
                                slot: rate_slot,
                                kind: PasteIssueKind::BadValue { reason },
                            });
                        }
                    }
                } else {
                    plan.skipped.insert(column_label);
                }
                continue;
            }
            if spec.reference {
                let row_record = working_rows.get(target_row).cloned();
                let table = if spec.field.is_some() {
                    match (schema, row_record.as_ref()) {
                        (Some(schema), Some(row_value)) => {
                            grid_column_reference_table(Some(schema), item_fields, spec, row_value)
                        }
                        _ => spec.row_path.last().and_then(|step| match step {
                            RowPathStep::Field(_) => match &spec.field {
                                Some(field) => match &field.reference {
                                    Some(eostudio_core::schema::FieldRef::Table(table)) => {
                                        Some(table.clone())
                                    }
                                    _ => None,
                                },
                                None => None,
                            },
                            RowPathStep::Index(_) => None,
                        }),
                    }
                } else {
                    spec.ref_table.clone()
                };
                let Some(table) = table else {
                    plan.issues.push(PasteIssue {
                        row: target_row,
                        column_label,
                        text: text.clone(),
                        slot: slot.clone(),
                        kind: PasteIssueKind::BadValue {
                            reason: "This record type has no destination for this reference."
                                .to_owned(),
                        },
                    });
                    continue;
                };
                let old_item = working_rows
                    .get(target_row)
                    .and_then(|row| value_at_row_steps(row, &spec.row_path))
                    .cloned();
                if let Some(stored) = copied_references
                    .and_then(|block| block.get(paste_row))
                    .and_then(|row| row.get(paste_col))
                    .and_then(|entry| entry.as_ref())
                    .filter(|entry| entry.table == table)
                {
                    let value = stored.value.clone();
                    assign_plan_value(&mut plan, &mut working_rows, &slot, value.clone());
                    couple_slot_amount_on_item_change(
                        &mut plan,
                        &mut working_rows,
                        project,
                        target,
                        path,
                        columns,
                        spec,
                        target_row,
                        old_item.as_ref(),
                        &value,
                        &pasted_columns,
                    );
                    continue;
                }
                let trimmed = text.trim();
                if trimmed == "(none)" {
                    let value = slot.empty.clone();
                    assign_plan_value(&mut plan, &mut working_rows, &slot, value.clone());
                    couple_slot_amount_on_item_change(
                        &mut plan,
                        &mut working_rows,
                        project,
                        target,
                        path,
                        columns,
                        spec,
                        target_row,
                        old_item.as_ref(),
                        &value,
                        &pasted_columns,
                    );
                    continue;
                }
                let refs = ref_cache
                    .entry(table.clone())
                    .or_insert_with(|| ReferenceChoices::build(project, &table));
                let matches = refs.matches(trimmed);
                if matches.len() == 1 {
                    let entry = &refs.entries[matches[0]];
                    let value = reference_value_for_column(project, spec, &table, &entry.key);
                    assign_plan_value(&mut plan, &mut working_rows, &slot, value.clone());
                    couple_slot_amount_on_item_change(
                        &mut plan,
                        &mut working_rows,
                        project,
                        target,
                        path,
                        columns,
                        spec,
                        target_row,
                        old_item.as_ref(),
                        &value,
                        &pasted_columns,
                    );
                    continue;
                }
                let candidate_indices = if matches.is_empty() {
                    refs.all_indices()
                } else {
                    matches
                };
                let choices: Vec<(Value, String)> = candidate_indices
                    .iter()
                    .map(|&index| {
                        let entry = &refs.entries[index];
                        (
                            reference_value_for_column(project, spec, &table, &entry.key),
                            entry.label.clone(),
                        )
                    })
                    .collect();
                plan.issues.push(PasteIssue {
                    row: target_row,
                    column_label,
                    text: text.clone(),
                    slot: slot.clone(),
                    kind: PasteIssueKind::Reference { choices },
                });
                continue;
            }
            let value = match &spec.ty {
                FieldType::Int { .. } => {
                    let trimmed = text.trim();
                    match trimmed.parse::<i64>() {
                        Ok(number) => {
                            let capacity = schema.and_then(|schema| {
                                schema.int_storage_capacity(field_path.as_str())
                            });
                            if let Some((min, max)) = capacity
                                && (number < min || number > max)
                            {
                                plan.issues.push(PasteIssue {
                                    row: target_row,
                                    column_label,
                                    text: text.clone(),
                                    slot: slot.clone(),
                                    kind: PasteIssueKind::BadValue {
                                        reason: format!(
                                            "{number} is outside the stored range {min}\u{2013}{max}"
                                        ),
                                    },
                                });
                                continue;
                            }
                            Some(Value::Int(number))
                        }
                        Err(_) => {
                            plan.issues.push(PasteIssue {
                                row: target_row,
                                column_label,
                                text: text.clone(),
                                slot: slot.clone(),
                                kind: PasteIssueKind::BadValue {
                                    reason: format!("`{trimmed}` is not a whole number"),
                                },
                            });
                            None
                        }
                    }
                }
                FieldType::String { max_length } => {
                    let clean = sanitize_pasted_text(text);
                    if clean.chars().count() > *max_length as usize {
                        plan.issues.push(PasteIssue {
                            row: target_row,
                            column_label,
                            text: text.clone(),
                            slot: slot.clone(),
                            kind: PasteIssueKind::BadValue {
                                reason: format!("longer than the maximum {max_length} characters"),
                            },
                        });
                        None
                    } else {
                        Some(Value::Str(clean))
                    }
                }
                FieldType::Bool => match parse_bool_text(text) {
                    Some(flag) => Some(Value::Bool(flag)),
                    None => {
                        plan.issues.push(PasteIssue {
                            row: target_row,
                            column_label,
                            text: text.clone(),
                            slot: slot.clone(),
                            kind: PasteIssueKind::BadValue {
                                reason: "Enter Yes or No.".to_owned(),
                            },
                        });
                        None
                    }
                },
                FieldType::Enum { name } => {
                    let resolved = schema.and_then(|schema| {
                        crate::display::enum_variant_from_label(schema, name, text).or_else(|| {
                            schema
                                .enum_def(name)
                                .is_some_and(|definition| {
                                    definition.values.contains_key(text.trim())
                                })
                                .then(|| text.trim().to_owned())
                        })
                    });
                    match resolved {
                        Some(variant) => Some(Value::Enum(variant)),
                        None => {
                            plan.issues.push(PasteIssue {
                                row: target_row,
                                column_label,
                                text: text.clone(),
                                slot: slot.clone(),
                                kind: PasteIssueKind::BadValue {
                                    reason: "not one of the listed choices".to_owned(),
                                },
                            });
                            None
                        }
                    }
                }
                FieldType::List { .. } | FieldType::Struct(_) => None,
            };
            if let Some(value) = value {
                assign_plan_value(&mut plan, &mut working_rows, &slot, value);
            }
        }
    }
    Ok(plan)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_paste_updates_for_test(
    project: &Project,
    target: &RecordRef,
    path: &FieldPath,
    schema_table: &str,
    columns: &[GridColumnSpec],
    item_fields: &[Field],
    current_rows: &[Value],
    start_row: usize,
    start_col: usize,
    text: &str,
) -> Result<Vec<(FieldPath, Value)>, String> {
    let plan = prepare_grid_paste(
        project,
        target,
        path,
        schema_table,
        columns,
        item_fields,
        None,
        current_rows,
        start_row,
        start_col,
        text,
        None,
    )?;
    Ok(plan.updates.into_iter().collect())
}

fn apply_paste_choices(plan: &mut GridPastePlan, chosen: &[usize]) {
    let issues = plan.issues.clone();
    for (index, issue) in issues.iter().enumerate() {
        let PasteIssueKind::Reference { choices } = &issue.kind else {
            continue;
        };
        let choice = chosen.get(index).copied().unwrap_or(0);
        let value = if choice == 0 {
            issue.slot.empty.clone()
        } else {
            choices
                .get(choice - 1)
                .map(|(value, _)| value.clone())
                .unwrap_or_else(|| issue.slot.empty.clone())
        };
        plan.assign(&issue.slot, value);
    }
}

fn build_paste_command(project: &Project, plan: &GridPastePlan) -> Result<Option<Command>, String> {
    let mut commands = Vec::new();
    let insert_at = plan.existing_len;
    for value in plan.new_rows.iter().rev() {
        commands.push(Command::InsertListItem {
            target: plan.target.clone(),
            path: plan.path.clone(),
            index: insert_at,
            value: value.clone(),
        });
    }
    for (field_path, new) in &plan.updates {
        let old = edit::value_at_editor(project, &plan.target, field_path)
            .map_err(|error| format!("Edit failed: {error}"))?;
        if &old != new {
            commands.push(Command::SetValue {
                target: plan.target.clone(),
                path: field_path.clone(),
                old,
                new: new.clone(),
            });
        }
    }
    match commands.len() {
        0 => Ok(None),
        1 => Ok(commands.pop()),
        _ => Ok(Some(Command::Composite(commands))),
    }
}

/// Stored reference values aligned with a copied cell block, so pasting our
/// own clipboard uses the exact records rather than matching display names.
fn collect_copied_references(
    app: &App,
    ctx: &RecordGridContext,
    r0: usize,
    r1: usize,
    c0: usize,
    c1: usize,
) -> Vec<Vec<Option<crate::app::CopiedReference>>> {
    let Some(open) = app.open.as_ref() else {
        return Vec::new();
    };
    let project = &open.project;
    let schema = project.schema(&ctx.schema_table);
    let mut out = Vec::new();
    for row in r0..=r1 {
        let mut line = Vec::new();
        for col in c0..=c1 {
            let Some(spec) = ctx.columns.get(col) else {
                line.push(None);
                continue;
            };
            if !spec.reference || spec.computed.is_some() {
                line.push(None);
                continue;
            }
            let table = if spec.field.is_some() {
                match (schema, ctx.rows.get(row)) {
                    (Some(schema), Some(row_value)) => {
                        grid_column_reference_table(Some(schema), &ctx.item_fields, spec, row_value)
                    }
                    _ => match &spec.field {
                        Some(field) => match &field.reference {
                            Some(eostudio_core::schema::FieldRef::Table(table)) => {
                                Some(table.clone())
                            }
                            _ => None,
                        },
                        None => None,
                    },
                }
            } else {
                spec.ref_table.clone()
            };
            let Some(table) = table else {
                line.push(None);
                continue;
            };
            let path = spec.cell_path(&ctx.path, row);
            let Ok(value) = edit::value_at_editor(project, &ctx.target, &path) else {
                line.push(None);
                continue;
            };
            line.push(Some(crate::app::CopiedReference { table, value }));
        }
        out.push(line);
    }
    out
}

fn copied_references_from_clipboard(
    app: &App,
    clipboard_text: &str,
) -> Option<Vec<Vec<Option<crate::app::CopiedReference>>>> {
    let Some(GridClipboard::RecordCells {
        text, references, ..
    }) = &app.grid_clipboard
    else {
        return None;
    };
    (text == clipboard_text).then(|| references.clone())
}

/// Copies the selected cell block as tab-separated display names/values. A
/// full-width block also keeps the stored row values for pasting back.
pub(crate) fn copy_selected_cells(
    app: &mut App,
    ui: &mut Ui<Msg>,
    ctx: &RecordGridContext,
) -> bool {
    let Some(((r0, c0), (r1, c1))) = ui[ctx.grid].selection() else {
        return false;
    };
    let (height, width) = (ui[ctx.grid].rows(), ui[ctx.grid].cols());
    if height == 0 || width == 0 {
        return false;
    }
    let (r0, r1) = (r0.min(r1).min(height - 1), r0.max(r1).min(height - 1));
    let (c0, c1) = (c0.min(c1).min(width - 1), c0.max(c1).min(width - 1));
    let text = (r0..=r1)
        .map(|row| {
            (c0..=c1)
                .map(|col| ui[ctx.grid].cell(row, col))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n");
    ui.set_clipboard_text(text.clone());
    let rows = (c0 == 0 && c1 + 1 == width).then(|| crate::app::RecordRowsClipboard {
        item_fields: ctx.item_fields.clone(),
        rows: ctx.rows.get(r0..=r1).unwrap_or(&[]).to_vec(),
        cut: false,
    });
    let references = collect_copied_references(app, ctx, r0, r1, c0, c1);
    app.grid_clipboard = Some(GridClipboard::RecordCells {
        text,
        rows,
        references,
    });
    let cells = (r1 - r0 + 1) * (c1 - c0 + 1);
    status::set_message(
        ui,
        app.status,
        format!("Copied {cells} cell{}", if cells == 1 { "" } else { "s" }),
    );
    true
}

/// Cut always copies whole rows (all display columns plus stored values) and
/// then removes the selected rows in one undo step.
pub(crate) fn cut_selected_rows(app: &mut App, ui: &mut Ui<Msg>, ctx: &RecordGridContext) -> bool {
    let Some(((r0, _), (r1, _))) = ui[ctx.grid].selection() else {
        return false;
    };
    let width = ui[ctx.grid].cols();
    if width == 0 || ctx.rows.is_empty() {
        return false;
    }
    let r0 = r0.min(r1).min(ctx.rows.len() - 1);
    let r1 = r0.max(r1).min(ctx.rows.len() - 1);
    let text = (r0..=r1)
        .map(|row| {
            (0..width)
                .map(|col| ui[ctx.grid].cell(row, col))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n");
    ui.set_clipboard_text(text.clone());
    let references = collect_copied_references(app, ctx, r0, r1, 0, width - 1);
    app.grid_clipboard = Some(GridClipboard::RecordCells {
        text,
        rows: Some(crate::app::RecordRowsClipboard {
            item_fields: ctx.item_fields.clone(),
            rows: ctx.rows.get(r0..=r1).unwrap_or(&[]).to_vec(),
            cut: true,
        }),
        references,
    });
    delete_rows(app, ui, &ctx.doc_key, &ctx.path, r0, r1)
}

/// Deletes the selected rows from a focused record grid context.
pub(crate) fn delete_selected_rows(
    app: &mut App,
    ui: &mut Ui<Msg>,
    ctx: &RecordGridContext,
) -> bool {
    let Some(((r0, _), (r1, _))) = selected_rows_columns(ui, ctx.grid) else {
        return false;
    };
    delete_rows(app, ui, &ctx.doc_key, &ctx.path, r0, r1)
}

fn current_grid_context(app: &App, doc: &DocKey, path: &FieldPath) -> Option<RecordGridContext> {
    let open = app.open.as_ref()?;
    let document = app.documents.iter().find(|document| &document.key == doc)?;
    let editor = document.editor.as_ref()?;
    let grid = editor.grids.get(path)?;
    let rows = match edit::value_at_editor(&open.project, &editor.target, path) {
        Ok(Value::List(rows)) => rows,
        _ => Vec::new(),
    };
    Some(RecordGridContext {
        doc_key: doc.clone(),
        path: path.clone(),
        grid: grid.grid,
        target: editor.target.clone(),
        rows,
        columns: grid.columns.clone(),
        item_fields: grid.item_fields.clone(),
        fixed_len: grid.fixed_len,
        schema_table: grid.schema_table.clone(),
    })
}

fn structured_rows_from_clipboard(
    app: &App,
    ctx: &RecordGridContext,
    clipboard_text: &str,
) -> Option<crate::app::RecordRowsClipboard> {
    let Some(GridClipboard::RecordCells {
        text,
        rows: Some(rows),
        ..
    }) = &app.grid_clipboard
    else {
        return None;
    };
    if text != clipboard_text || rows.item_fields != ctx.item_fields || rows.rows.is_empty() {
        return None;
    }
    Some(rows.clone())
}

fn apply_structured_rows(
    app: &mut App,
    ui: &mut Ui<Msg>,
    ctx: &RecordGridContext,
    rows: &crate::app::RecordRowsClipboard,
) -> bool {
    let existing_len = ctx.rows.len();
    let selection = selected_rows_columns(ui, ctx.grid);
    let start_row = if rows.cut {
        selection
            .map(|(_, (r1, _))| (r1 + 1).min(existing_len))
            .unwrap_or(existing_len)
    } else {
        selection
            .map(|((r0, _), _)| r0.min(existing_len))
            .unwrap_or(0)
    };
    let desired_len = if rows.cut {
        existing_len + rows.rows.len()
    } else {
        existing_len.max(start_row + rows.rows.len())
    };
    if let Some(max) = ctx.fixed_len
        && desired_len > max
    {
        report(
            app,
            ui,
            "The copied rows do not fit in this fixed list.".to_owned(),
        );
        return false;
    }
    let mut commands = Vec::new();
    if rows.cut {
        for (offset, value) in rows.rows.iter().enumerate() {
            commands.push(Command::InsertListItem {
                target: ctx.target.clone(),
                path: ctx.path.clone(),
                index: start_row + offset,
                value: value.clone(),
            });
        }
    } else {
        for (offset, value) in rows.rows.iter().enumerate() {
            let target_row = start_row + offset;
            if target_row < existing_len {
                let old = match ctx.rows.get(target_row) {
                    Some(old) => old.clone(),
                    None => continue,
                };
                if &old != value {
                    commands.push(Command::SetValue {
                        target: ctx.target.clone(),
                        path: ctx.path.index(target_row),
                        old,
                        new: value.clone(),
                    });
                }
            } else {
                commands.push(Command::InsertListItem {
                    target: ctx.target.clone(),
                    path: ctx.path.clone(),
                    index: target_row,
                    value: value.clone(),
                });
            }
        }
    }
    let command = match commands.len() {
        0 => {
            status::set_message(ui, app.status, "Nothing was pasted".to_owned());
            return true;
        }
        1 => commands.pop().unwrap_or(Command::Composite(Vec::new())),
        _ => Command::Composite(commands),
    };
    match app.execute_command(ui, &ctx.doc_key, command, false) {
        Ok(()) => {
            app.pending_new_row = None;
            app.clear_grid_errors_for(&ctx.doc_key, &ctx.path);
            app.refresh_fields_for_doc(ui, &ctx.doc_key);
            app.refresh_grid_for_doc(ui, &ctx.doc_key, &ctx.path);
            let last_col = ui[ctx.grid].cols().saturating_sub(1);
            let start = start_row;
            let end = start_row + rows.rows.len().saturating_sub(1);
            select_block(
                app,
                ui,
                &ctx.doc_key,
                &ctx.path,
                (start, 0),
                (end, last_col),
            );
            app.refresh_after_selection(ui, &ctx.doc_key);
            app.refresh_commands(ui);
            report(
                app,
                ui,
                format!(
                    "Pasted {} row{}",
                    rows.rows.len(),
                    if rows.rows.len() == 1 { "" } else { "s" }
                ),
            );
            true
        }
        Err(message) => {
            report(app, ui, message);
            false
        }
    }
}

/// Pastes the system clipboard's tab-separated text into the grid starting at
/// the selected cell, adding rows as needed. Unresolved references and bad
/// values are listed in one review dialog before anything is changed.
pub(crate) fn paste_from_clipboard(
    app: &mut App,
    ui: &mut Ui<Msg>,
    ctx: &RecordGridContext,
) -> bool {
    let clipboard_text = ui.clipboard_text().to_owned();
    if clipboard_text.is_empty() {
        return false;
    }
    if app.grid_paste_dialog.is_some() {
        status::set_message(ui, app.status, "Close the paste dialog first".to_owned());
        return true;
    }
    finish_pending_row(app, ui);
    let Some(ctx) = current_grid_context(app, &ctx.doc_key, &ctx.path) else {
        status::set_message(
            ui,
            app.status,
            "The record grid is no longer open".to_owned(),
        );
        return true;
    };
    if let Some(rows) = structured_rows_from_clipboard(app, &ctx, &clipboard_text) {
        return apply_structured_rows(app, ui, &ctx, &rows);
    }
    let Some(project) = project_clone(app) else {
        return false;
    };
    let start = ui[ctx.grid]
        .selection()
        .map(|((row, col), _)| (row, col))
        .unwrap_or((0, 0));
    let copied_references = copied_references_from_clipboard(app, &clipboard_text);
    let plan = match prepare_grid_paste(
        &project,
        &ctx.target,
        &ctx.path,
        &ctx.schema_table,
        &ctx.columns,
        &ctx.item_fields,
        ctx.fixed_len,
        &ctx.rows,
        start.0,
        start.1,
        &clipboard_text,
        copied_references.as_deref(),
    ) {
        Ok(plan) => plan,
        Err(message) => {
            status::set_message(ui, app.status, message);
            return true;
        }
    };
    if plan.cells.is_empty() {
        return true;
    }
    if plan.issues.is_empty() {
        apply_paste_plan(app, ui, &ctx.doc_key, plan, &[]);
    } else {
        let dialog = show_paste_dialog(
            ui,
            app.form,
            ctx.doc_key.clone(),
            &ctx.path,
            &clipboard_text,
            start,
            project.revision(),
            std::sync::Arc::as_ptr(&project) as usize,
            &ctx.rows,
            plan,
        );
        app.grid_paste_dialog = Some(dialog);
    }
    true
}

fn apply_paste_plan(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: &DocKey,
    mut plan: GridPastePlan,
    chosen: &[usize],
) {
    apply_paste_choices(&mut plan, chosen);
    let Some(project) = project_clone(app) else {
        return;
    };
    let command = match build_paste_command(&project, &plan) {
        Ok(Some(command)) => command,
        Ok(None) => {
            let message = if plan.skipped.is_empty() {
                "Nothing was pasted".to_owned()
            } else {
                format!(
                    "{} could not be pasted",
                    plan.skipped.iter().cloned().collect::<Vec<_>>().join(", ")
                )
            };
            status::set_message(ui, app.status, message);
            return;
        }
        Err(message) => {
            status::set_message(ui, app.status, message);
            return;
        }
    };
    let cell_count: usize = plan
        .cells
        .iter()
        .map(|row| row.iter().filter(|c| !c.is_empty()).count())
        .sum();
    match app.execute_command(ui, doc, command, false) {
        Ok(()) => {
            app.pending_new_row = None;
            app.clear_grid_errors_for(doc, &plan.path);
            app.refresh_fields_for_doc(ui, doc);
            app.refresh_grid_for_doc(ui, doc, &plan.path);
            select_block(
                app,
                ui,
                doc,
                &plan.path,
                (plan.start_row, plan.start_col),
                (plan.end_row, plan.end_col),
            );
            app.refresh_after_selection(ui, doc);
            app.refresh_commands(ui);
            let rows = plan.cells.len();
            let mut message = if rows > 1 {
                format!("Pasted {rows} rows ({} cells)", cell_count.max(1))
            } else {
                format!(
                    "Pasted {} cell{}",
                    cell_count.max(1),
                    if cell_count <= 1 { "" } else { "s" }
                )
            };
            if !plan.skipped.is_empty() {
                message.push_str(&format!(
                    "; {} could not be pasted",
                    plan.skipped.iter().cloned().collect::<Vec<_>>().join(", ")
                ));
            }
            status::set_message(ui, app.status, message);
        }
        Err(message) => status::set_message(ui, app.status, message),
    }
}

#[derive(Debug, Clone)]
struct PasteReferenceGroup {
    indices: Vec<usize>,
    column_label: String,
    text: String,
    key: String,
    rows: Vec<usize>,
    choices: Vec<(Value, String)>,
}

#[derive(Debug, Clone)]
enum PasteDialogEntry {
    Reference(usize),
    BadValue { issue: usize, reason: String },
}

/// The small, height-limited review dialog for pasted reference names and bad
/// values. Same column and name share one picker.
pub(crate) struct GridPasteDialog {
    pub(crate) form: FormId,
    pub(crate) doc: DocKey,
    path: FieldPath,
    text: String,
    start_row: usize,
    start_col: usize,
    revision: u64,
    project_identity: usize,
    rows_snapshot: Vec<Value>,
    plan: GridPastePlan,
    groups: Vec<PasteReferenceGroup>,
    choices: Vec<usize>,
}

fn short_text(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

fn build_reference_groups(
    plan: &GridPastePlan,
) -> (Vec<PasteReferenceGroup>, Vec<PasteDialogEntry>) {
    let mut groups: Vec<PasteReferenceGroup> = Vec::new();
    let mut entries: Vec<PasteDialogEntry> = Vec::new();
    for (issue_index, issue) in plan.issues.iter().enumerate() {
        match &issue.kind {
            PasteIssueKind::Reference { choices } => {
                let key = issue.text.trim().to_lowercase();
                if let Some(group_index) = groups.iter().position(|group| {
                    group.column_label == issue.column_label
                        && group.key == key
                        && group.choices == *choices
                }) {
                    groups[group_index].indices.push(issue_index);
                    groups[group_index].rows.push(issue.row);
                } else {
                    let group_index = groups.len();
                    groups.push(PasteReferenceGroup {
                        indices: vec![issue_index],
                        column_label: issue.column_label.clone(),
                        text: issue.text.clone(),
                        key,
                        rows: vec![issue.row],
                        choices: choices.clone(),
                    });
                    entries.push(PasteDialogEntry::Reference(group_index));
                }
            }
            PasteIssueKind::BadValue { reason } => entries.push(PasteDialogEntry::BadValue {
                issue: issue_index,
                reason: reason.clone(),
            }),
        }
    }
    (groups, entries)
}

#[allow(clippy::too_many_arguments)]
fn show_paste_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    doc: DocKey,
    path: &FieldPath,
    clipboard_text: &str,
    start: (usize, usize),
    revision: u64,
    project_identity: usize,
    rows_snapshot: &[Value],
    plan: GridPastePlan,
) -> GridPasteDialog {
    let width = 640;
    let list_max_height = 400;
    let (groups, entries) = build_reference_groups(&plan);
    let bad_count = entries
        .iter()
        .filter(|entry| matches!(entry, PasteDialogEntry::BadValue { .. }))
        .count();
    let heading = if !groups.is_empty() {
        Some(if bad_count > 0 {
            "Choose a record for each pasted name, or leave it empty. The values below were not pasted."
        } else {
            "Choose a record for each pasted name, or leave the cell empty."
        })
    } else if bad_count > 0 {
        Some("These pasted values were not used:")
    } else {
        None
    };
    let heading_height = if heading.is_some() { 32 } else { 0 };
    let mut content_y = 6;
    let mut entry_positions = Vec::with_capacity(entries.len());
    for entry in &entries {
        entry_positions.push(content_y);
        content_y += match entry {
            PasteDialogEntry::Reference(_) => 26,
            PasteDialogEntry::BadValue { .. } => 19,
        };
    }
    let content_height = content_y + 4;
    let list_height = content_height.clamp(24, list_max_height);
    let list_y = 12 + heading_height;
    let button_y = list_y + list_height + 10;
    let height = button_y + 23 + 12;
    let result_doc = doc.clone();
    let mut form = ui
        .form()
        .caption("Paste from Spreadsheet")
        .client_size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| {
            Msg::Editor(EditorMsg::GridPasteResult {
                doc: result_doc.clone(),
                result,
            })
        });
    if let Some(heading) = heading {
        form.add(
            Label::new(heading)
                .show_accel_char(false)
                .word_wrap(true)
                .bounds(14, 12, width - 28, 28),
        );
    }
    let scroll = form.add(ScrollBox::new().bounds(14, list_y, width - 28, list_height));
    let cancel_x = width - 14 - 80;
    let ok_x = cancel_x - 8 - 80;
    let _ = form.add(
        Button::new("&OK")
            .default(true)
            .modal_result(ModalResult::Ok)
            .bounds(ok_x, button_y, 80, 23),
    );
    let _ = form.add(
        Button::new("Cancel")
            .cancel(true)
            .modal_result(ModalResult::Cancel)
            .bounds(cancel_x, button_y, 80, 23),
    );
    let form_id = form.id();
    let combo_x = 260;
    let combo_width = 320;
    for (entry, y) in entries.iter().zip(entry_positions.iter().copied()) {
        match entry {
            PasteDialogEntry::Reference(group_index) => {
                let group = &groups[*group_index];
                ui.add(
                    scroll,
                    Label::new(if group.rows.len() == 1 {
                        format!(
                            "{} (row {}): \"{}\"",
                            group.column_label,
                            group.rows[0] + 1,
                            short_text(&group.text, 32)
                        )
                    } else {
                        format!(
                            "{}: \"{}\" (used in {} rows)",
                            group.column_label,
                            short_text(&group.text, 24),
                            group.rows.len()
                        )
                    })
                    .show_accel_char(false)
                    .bounds(6, y + 3, combo_x - 12, 16),
                );
                let mut items = vec!["(leave empty)".to_owned()];
                items.extend(group.choices.iter().map(|(_, name)| short_text(name, 44)));
                let combo_doc = doc.clone();
                let group_index = *group_index;
                ui.add(
                    scroll,
                    ComboBox::new()
                        .with_accessible_name(format!("{} choice", group.column_label))
                        .style(ComboStyle::DropDownList)
                        .items(items)
                        .with_selected(0)
                        .bounds(combo_x, y, combo_width, 21)
                        .on_change(move |row| {
                            Msg::Editor(EditorMsg::GridPasteChoice {
                                doc: combo_doc.clone(),
                                issue: group_index,
                                choice: row.unwrap_or(0),
                            })
                        }),
                );
            }
            PasteDialogEntry::BadValue { issue, reason } => {
                let issue = &plan.issues[*issue];
                ui.add(
                    scroll,
                    Label::new(format!(
                        "{} (row {}): \"{}\" \u{2014} {}",
                        issue.column_label,
                        issue.row + 1,
                        short_text(&issue.text, 28),
                        short_text(reason, 50)
                    ))
                    .show_accel_char(false)
                    .bounds(6, y, width - 28 - 28, 16),
                );
            }
        }
    }
    GridPasteDialog {
        form: form_id,
        doc,
        path: path.clone(),
        text: clipboard_text.to_owned(),
        start_row: start.0,
        start_col: start.1,
        revision,
        project_identity,
        rows_snapshot: rows_snapshot.to_vec(),
        plan,
        choices: vec![0; groups.len()],
        groups,
    }
}

/// The review dialog's reference picker chose an entry for one group.
pub(crate) fn handle_paste_choice(app: &mut App, doc: DocKey, group: usize, choice: usize) {
    let Some(dialog) = app.grid_paste_dialog.as_mut() else {
        return;
    };
    if dialog.doc != doc {
        return;
    }
    if let Some(slot) = dialog.choices.get_mut(group) {
        *slot = choice;
    }
}

/// The review dialog closed with OK or Cancel.
pub(crate) fn handle_paste_result(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    result: ModalResult,
) {
    let Some(dialog) = app.grid_paste_dialog.take() else {
        return;
    };
    if dialog.doc != doc {
        app.grid_paste_dialog = Some(dialog);
        return;
    }
    ui.close(dialog.form);
    if result != ModalResult::Ok {
        status::set_message(ui, app.status, "Paste canceled".to_owned());
        return;
    }
    let doc = dialog.doc.clone();
    let Some(project) = project_clone(app) else {
        return;
    };
    let revision = project.revision();
    let identity = std::sync::Arc::as_ptr(&project) as usize;
    let current_ctx = current_grid_context(app, &doc, &dialog.path);
    let list_or_record_changed = revision != dialog.revision
        || identity != dialog.project_identity
        || current_ctx
            .as_ref()
            .is_none_or(|ctx| ctx.rows != dialog.rows_snapshot);
    if list_or_record_changed {
        let Some(ctx) = current_ctx else {
            status::set_message(
                ui,
                app.status,
                "The record grid is no longer open; nothing was pasted".to_owned(),
            );
            return;
        };
        let copied_references = copied_references_from_clipboard(app, &dialog.text);
        let plan = match prepare_grid_paste(
            &project,
            &ctx.target,
            &ctx.path,
            &ctx.schema_table,
            &ctx.columns,
            &ctx.item_fields,
            ctx.fixed_len,
            &ctx.rows,
            dialog.start_row,
            dialog.start_col,
            &dialog.text,
            copied_references.as_deref(),
        ) {
            Ok(plan) => plan,
            Err(message) => {
                status::set_message(ui, app.status, message);
                return;
            }
        };
        if !plan.issues.is_empty() {
            status::set_message(
                ui,
                app.status,
                "The list changed while the paste dialog was open; nothing was pasted".to_owned(),
            );
            return;
        }
        apply_paste_plan(app, ui, &doc, plan, &[]);
        return;
    }
    let mut issue_choices = vec![0usize; dialog.plan.issues.len()];
    for (group, choice) in dialog.groups.iter().zip(dialog.choices.iter()) {
        for &issue in &group.indices {
            if let Some(slot) = issue_choices.get_mut(issue) {
                *slot = *choice;
            }
        }
    }
    apply_paste_plan(app, ui, &doc, dialog.plan, &issue_choices);
}
