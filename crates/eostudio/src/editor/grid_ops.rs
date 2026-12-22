//! Shared record-grid behaviour: whole-selection row commands, keyboard entry
//! cleanup, the tab-separated clipboard with its unresolved-name dialog, the
//! unified right-click menu and remembered column widths.

use bevel::{
    BorderStyle, Button, ComboBox, ComboStyle, FormId, Grid, Handle, Key as BevelKey, Label, Menu,
    MenuItem, ModalResult, Modifiers, Point, Rect, Shortcut, Ui, WidgetId,
};
use eostudio_core::edit::{self, Command, FieldPath, RecordRef};
use eostudio_core::keys::Key;
use eostudio_core::project::Project;
use eostudio_core::record::{RefValue, Value};
use eostudio_core::schema::{Field, FieldType, Schema};

use crate::app::{App, GridClipboard, RecordGridContext};
use crate::documents::DocKey;
use crate::editor::coord_picker;
use crate::editor::record::{ComputedColumn, GridColumnSpec, grid_column_key};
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
    let rows = match edit::value_at(&open.project, &editor.target, path) {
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
    ui[grid].select(Some((row, 0)));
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
    let value = match edit::default_list_item(&project, &info.target, &path) {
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
    let Some(default) = (match edit::default_list_item(&project, &info.target, &path) {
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
    let value = edit::value_at(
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
    let Some((document_index, value)) = pending_row_untouched(app, &pending) else {
        return;
    };
    if value != pending.default {
        return;
    }
    let Some(open) = app.open.as_ref() else {
        return;
    };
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
    let _ = open;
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
    if grid.is_some_and(|grid| new == Some(grid.id())) {
        return;
    }
    finish_pending_row(app, ui);
}

/// A row command or paste without keyboard cleanup: the row now has user
/// intent, so simply forget the pending marker.
pub(crate) fn cancel_pending_row(app: &mut App, ui: &mut Ui<Msg>) {
    if app.grid_paste_dialog.is_some() {
        return;
    }
    let _ = ui;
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
        app.clear_grid_errors_for(&doc, &path);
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

/// The user resized a record grid column: remember it per table and column.
pub(crate) fn handle_column_resized(
    app: &mut App,
    ui: &mut Ui<Msg>,
    doc: DocKey,
    path: FieldPath,
    col: usize,
    width: i32,
) {
    let Some(key) = app.current_project_key.clone() else {
        return;
    };
    let Some((table, column_key)) = app
        .documents
        .iter_mut()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_mut())
        .and_then(|editor| editor.grids.get_mut(&path))
        .and_then(|grid| {
            let spec = grid.columns.get(col)?;
            let key = grid_column_key(spec);
            grid.user_widths.borrow_mut().insert(key.clone());
            Some((grid.schema_table.clone(), key))
        })
    else {
        return;
    };
    app.settings
        .set_grid_column_width(&key, &table, &column_key, width);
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
    if let Some(field) = &spec.field {
        let schema = schema?;
        let record = match info.rows.get(row) {
            Some(Value::Struct(record)) => record,
            _ => {
                return schema
                    .field(&field.name)
                    .and_then(|field| match &field.reference {
                        Some(eostudio_core::schema::FieldRef::Table(table)) => Some(table.clone()),
                        _ => None,
                    });
            }
        };
        edit::field_reference_table(field, &info.item_fields, schema, record)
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
    let table = if let Some(field) = &spec.field {
        column_target_table(schema, &info, &spec, row).or_else(|| {
            let cell_path = path.index(row).field(&field.name);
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
            "Reference has no target table for this record type".to_owned(),
        );
        return;
    };
    let cell_path = match &spec.field {
        Some(field) => path.index(row).field(&field.name),
        None => path.index(row),
    };
    let value =
        edit::value_at(&project, &info.target, &cell_path).unwrap_or(Value::Ref(RefValue::None));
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
    let Some(open) = app.open.as_ref() else {
        return false;
    };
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
        if let Some((row, col)) = ui[grid.grid].hit_test(local, font.as_ref(), &metrics) {
            found = Some((path.clone(), row, col, local));
            break;
        }
    }
    let _ = open;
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
        ui[info.grid].select(Some((row, col)));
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
    let selection_rows = ui[info.grid]
        .selection()
        .map(|((r0, _), (r1, _))| (r0.min(r1), r0.max(r1)));
    let can_move_up = selection_rows.is_some_and(|(r0, _)| r0 > 0);
    let can_move_down = selection_rows.is_some_and(|(_, r1)| r1 + 1 < info.rows.len());

    let mut menu = Menu::new()
        .item(
            MenuItem::new("&Pick\u{2026}")
                .shortcut(Shortcut::new(BevelKey::F(2), Modifiers::NONE))
                .enabled(is_reference)
                .on_click(Msg::Editor(EditorMsg::GridPick {
                    doc: doc.clone(),
                    path: path.clone(),
                    row,
                    col,
                })),
        )
        .item(
            MenuItem::new("&Open")
                .shortcut(Shortcut::new(BevelKey::F(12), Modifiers::NONE))
                .enabled(is_reference)
                .on_click(Msg::Editor(EditorMsg::GridOpen {
                    doc: doc.clone(),
                    path: path.clone(),
                    row,
                    col,
                })),
        )
        .item(
            MenuItem::new("&Duplicate")
                .shortcut(Shortcut::command('d'))
                .enabled(has_selection && !fixed)
                .on_click(Msg::Editor(EditorMsg::DuplicateRow {
                    doc: doc.clone(),
                    path: path.clone(),
                })),
        )
        .item(
            MenuItem::new("Move &Up")
                .shortcut(Shortcut::new(BevelKey::Up, Modifiers::ALT))
                .enabled(can_move_up)
                .on_click(Msg::Editor(EditorMsg::MoveRow {
                    doc: doc.clone(),
                    path: path.clone(),
                    delta: -1,
                })),
        )
        .item(
            MenuItem::new("Move &Down")
                .shortcut(Shortcut::new(BevelKey::Down, Modifiers::ALT))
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
                .shortcut(Shortcut::command('x'))
                .enabled(has_selection && !fixed)
                .on_click(Msg::Menu(crate::msg::MenuMsg::Cut)),
        )
        .item(
            MenuItem::new("&Copy")
                .shortcut(Shortcut::command('c'))
                .enabled(has_selection)
                .on_click(Msg::Menu(crate::msg::MenuMsg::Copy)),
        )
        .item(
            MenuItem::new("&Paste")
                .shortcut(Shortcut::command('v'))
                .enabled(!ui.clipboard_text().is_empty())
                .on_click(Msg::Menu(crate::msg::MenuMsg::Paste)),
        )
        .item(
            MenuItem::new("&Delete")
                .shortcut(Shortcut::new(BevelKey::Delete, Modifiers::NONE))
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
    /// Path for an existing row update (also used to resolve the schema field
    /// for new rows).
    field_path: FieldPath,
    /// Field name when the row is a struct and the value is a struct field.
    field_name: Option<String>,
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
    col: usize,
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
    updates: Vec<(FieldPath, Value)>,
    issues: Vec<PasteIssue>,
    cells: Vec<Vec<String>>,
}

impl GridPastePlan {
    fn assign(&mut self, row: usize, col: usize, slot: &PasteSlot, value: Value) {
        let _ = (row, col);
        if slot.row < self.existing_len {
            if let Some(existing) = self
                .updates
                .iter_mut()
                .find(|(path, _)| path == &slot.field_path)
            {
                existing.1 = value;
            } else {
                self.updates.push((slot.field_path.clone(), value));
            }
            return;
        }
        let Some(index) = slot.row.checked_sub(self.existing_len) else {
            return;
        };
        let Some(new_row) = self.new_rows.get_mut(index) else {
            return;
        };
        if let Some(field_name) = &slot.field_name {
            if let Value::Struct(record) = new_row {
                record.insert(field_name.clone(), value);
            }
        } else {
            *new_row = value;
        }
    }
}

fn parse_paste_grid(text: &str) -> Result<Vec<Vec<String>>, String> {
    if text.len() > MAX_PASTE_BYTES {
        return Err("The pasted text is too large to paste. Copy a smaller block.".to_owned());
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
    if body.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<Vec<String>> = body
        .split('\n')
        .map(|line| line.split('\t').map(str::to_owned).collect())
        .collect();
    if rows.len() > MAX_PASTE_ROWS {
        return Err("The pasted text has too many rows to paste at once.".to_owned());
    }
    let cells: usize = rows.iter().map(Vec::len).sum();
    if cells > MAX_PASTE_CELLS {
        return Err("The pasted text has too many cells to paste at once.".to_owned());
    }
    Ok(rows)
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
        field_name: spec.field.as_ref().map(|field| field.name.clone()),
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
            updates: Vec::new(),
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
    let mut plan = GridPastePlan {
        target: target.clone(),
        path: path.clone(),
        start_row,
        start_col,
        end_row: start_row + parsed.len().saturating_sub(1),
        end_col: start_col + width.saturating_sub(1),
        existing_len,
        new_rows: Vec::with_capacity(add_rows),
        updates: Vec::new(),
        issues: Vec::new(),
        cells: parsed.clone(),
    };
    for _ in 0..add_rows {
        let value = if let Some(value) = &default_row {
            value.clone()
        } else {
            let value = edit::default_list_item(project, target, path)
                .map_err(|error| format!("Edit failed: {error}"))?;
            default_row = Some(value.clone());
            value
        };
        plan.new_rows.push(value);
    }
    let schema = project.schema(schema_table);
    for (paste_row, row_cells) in parsed.iter().enumerate() {
        let target_row = start_row + paste_row;
        let row_record: Option<Value> = current_rows
            .get(target_row)
            .or_else(|| {
                target_row
                    .checked_sub(existing_len)
                    .and_then(|index| plan.new_rows.get(index))
            })
            .cloned();
        for (paste_col, text) in row_cells.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let col = start_col + paste_col;
            let spec = &columns[col];
            let column_label = spec.label.clone();
            if let Some(computed) = &spec.computed {
                if let ComputedColumn::DropRatePercent { field } = computed {
                    let field_path = path.index(target_row).field(field);
                    let binds = match eostudio_core::drops::parse_percent_text(text) {
                        Ok(rate) => Some(Value::Int(rate)),
                        Err(reason) => {
                            let slot = PasteSlot {
                                row: target_row,
                                field_path: field_path.clone(),
                                field_name: Some(field.clone()),
                                empty: Value::Int(0),
                            };
                            plan.issues.push(PasteIssue {
                                row: target_row,
                                col,
                                column_label,
                                text: text.clone(),
                                slot: slot.clone(),
                                kind: PasteIssueKind::BadValue { reason },
                            });
                            None
                        }
                    };
                    if let Some(value) = binds {
                        let slot = PasteSlot {
                            row: target_row,
                            field_path,
                            field_name: Some(field.clone()),
                            empty: Value::Int(0),
                        };
                        plan.assign(target_row, col, &slot, value);
                    }
                }
                continue;
            }
            let field_path = match &spec.field {
                Some(field) => path.index(target_row).field(&field.name),
                None => path.index(target_row),
            };
            let slot = cell_slot(
                spec,
                target_row,
                field_path.clone(),
                empty_value_for_column(spec),
            );
            if spec.reference {
                let table = if let Some(field) = &spec.field {
                    match (schema, row_record.as_ref()) {
                        (Some(schema), Some(Value::Struct(record))) => {
                            edit::field_reference_table(field, item_fields, schema, record)
                        }
                        _ => spec.ref_table.clone(),
                    }
                } else {
                    spec.ref_table.clone()
                };
                let Some(table) = table else {
                    plan.issues.push(PasteIssue {
                        row: target_row,
                        col,
                        column_label,
                        text: text.clone(),
                        slot: slot.clone(),
                        kind: PasteIssueKind::BadValue {
                            reason: "no target table for this reference".to_owned(),
                        },
                    });
                    continue;
                };
                let trimmed = text.trim();
                if trimmed == "(none)" {
                    plan.assign(target_row, col, &slot, slot.empty.clone());
                    continue;
                }
                let entries: Vec<(Key, String)> = entry_keys(project, &table)
                    .into_iter()
                    .map(|key| {
                        let name = record_label(project, &table, &key);
                        (key, name)
                    })
                    .collect();
                let needle = trimmed.to_lowercase();
                let matches: Vec<(Key, String)> = entries
                    .iter()
                    .filter(|(key, name)| {
                        name.to_lowercase() == needle || key.as_str().to_lowercase() == needle
                    })
                    .cloned()
                    .collect();
                let candidates = if matches.len() == 1 {
                    vec![matches[0].clone()]
                } else if matches.is_empty() {
                    entries
                } else {
                    matches
                };
                if candidates.len() == 1 {
                    let (key, _) = &candidates[0];
                    let value = reference_value_for_column(project, spec, &table, key);
                    plan.assign(target_row, col, &slot, value);
                    continue;
                }
                let choices: Vec<(Value, String)> = candidates
                    .iter()
                    .map(|(key, name)| {
                        (
                            reference_value_for_column(project, spec, &table, key),
                            name.clone(),
                        )
                    })
                    .collect();
                plan.issues.push(PasteIssue {
                    row: target_row,
                    col,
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
                                    col,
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
                                col,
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
                    if text.chars().count() > *max_length as usize {
                        plan.issues.push(PasteIssue {
                            row: target_row,
                            col,
                            column_label,
                            text: text.clone(),
                            slot: slot.clone(),
                            kind: PasteIssueKind::BadValue {
                                reason: format!("longer than the maximum {max_length} characters"),
                            },
                        });
                        None
                    } else {
                        Some(Value::Str(text.clone()))
                    }
                }
                FieldType::Bool => match parse_bool_text(text) {
                    Some(flag) => Some(Value::Bool(flag)),
                    None => {
                        plan.issues.push(PasteIssue {
                            row: target_row,
                            col,
                            column_label,
                            text: text.clone(),
                            slot: slot.clone(),
                            kind: PasteIssueKind::BadValue {
                                reason: format!("`{}` is not a boolean", text.trim()),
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
                                col,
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
                plan.assign(target_row, col, &slot, value);
            }
        }
    }
    Ok(plan)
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
        plan.assign(issue.row, issue.col, &issue.slot, value);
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
        let old = edit::value_at(project, &plan.target, field_path)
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

/// Copies the selected cell block as tab-separated display names/values.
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
    app.grid_clipboard = Some(GridClipboard::RecordCells);
    let cells = (r1 - r0 + 1) * (c1 - c0 + 1);
    status::set_message(
        ui,
        app.status,
        format!("Copied {cells} cell{}", if cells == 1 { "" } else { "s" }),
    );
    true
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
    let Some(project) = project_clone(app) else {
        return false;
    };
    let start = ui[ctx.grid]
        .selection()
        .map(|((row, col), _)| (row, col))
        .unwrap_or((0, 0));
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
        let dialog = show_paste_dialog(ui, app.form, ctx.doc_key.clone(), plan);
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
            status::set_message(ui, app.status, "Nothing was pasted".to_owned());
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
            let message = if rows > 1 {
                format!("Pasted {rows} rows ({} cells)", cell_count.max(1))
            } else {
                format!(
                    "Pasted {} cell{}",
                    cell_count.max(1),
                    if cell_count <= 1 { "" } else { "s" }
                )
            };
            status::set_message(ui, app.status, message);
        }
        Err(message) => status::set_message(ui, app.status, message),
    }
}

/// The small review dialog for pasted reference names and bad values.
pub(crate) struct GridPasteDialog {
    pub(crate) form: FormId,
    pub(crate) doc: DocKey,
    plan: GridPastePlan,
    choices: Vec<usize>,
    #[allow(dead_code)]
    combos: Vec<(usize, Handle<ComboBox<Msg>>)>,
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

fn show_paste_dialog(
    ui: &mut Ui<Msg>,
    owner: FormId,
    doc: DocKey,
    plan: GridPastePlan,
) -> GridPasteDialog {
    let width = 640;
    let label_width = 268;
    let field_x = 286;
    let field_width = width - field_x - 14;
    let ref_count = plan
        .issues
        .iter()
        .filter(|issue| matches!(issue.kind, PasteIssueKind::Reference { .. }))
        .count();
    let bad_count = plan.issues.len() - ref_count;
    let mut y = 12;
    let mut heading = None;
    let mut labels_and_boxes = Vec::new();
    let mut combo_specs: Vec<(usize, Vec<String>)> = Vec::new();
    if ref_count > 0 {
        heading = Some(if bad_count > 0 {
            "Choose a record for each pasted name, or leave it empty. The values below were not pasted."
        } else {
            "Choose a record for each pasted name, or leave the cell empty."
        });
    } else if bad_count > 0 {
        heading = Some("These pasted values were not used:");
    }
    if let Some(text) = heading {
        let label = Label::new(text)
            .show_accel_char(false)
            .word_wrap(true)
            .bounds(14, y, width - 28, 28);
        labels_and_boxes.push(label);
        y += 32;
    }
    for (issue_index, issue) in plan.issues.iter().enumerate() {
        match &issue.kind {
            PasteIssueKind::Reference { choices } => {
                let label = Label::new(format!(
                    "{} (row {}): \"{}\"",
                    issue.column_label,
                    issue.row + 1,
                    short_text(&issue.text, 32)
                ))
                .show_accel_char(false)
                .bounds(14, y + 3, label_width, 16);
                labels_and_boxes.push(label);
                let mut items = vec!["(leave empty)".to_owned()];
                items.extend(choices.iter().map(|(_, name)| short_text(name, 40)));
                combo_specs.push((issue_index, items));
                y += 26;
            }
            PasteIssueKind::BadValue { reason } => {
                let label = Label::new(format!(
                    "{} (row {}): \"{}\" \u{2014} {}",
                    issue.column_label,
                    issue.row + 1,
                    short_text(&issue.text, 28),
                    short_text(reason, 70)
                ))
                .show_accel_char(false)
                .bounds(14, y, width - 28, 16);
                labels_and_boxes.push(label);
                y += 19;
            }
        }
    }
    y += 8;
    let button_y = y;
    let height = button_y + 23 + 14;
    let result_doc = doc.clone();
    let mut form = ui
        .form()
        .caption("Paste from Spreadsheet")
        .size(width, height)
        .border(BorderStyle::Dialog)
        .modal(owner)
        .centered()
        .on_result(move |result| {
            Msg::Editor(EditorMsg::GridPasteResult {
                doc: result_doc.clone(),
                result,
            })
        });
    for label in labels_and_boxes {
        form.add(label);
    }
    // Recompute combo positions alongside labels in order.
    let mut cursor_y = 12;
    if !plan.issues.is_empty() {
        cursor_y += 32;
    }
    let doc_for_choice = doc.clone();
    let mut combos = Vec::new();
    for (issue_index, issue) in plan.issues.iter().enumerate() {
        match &issue.kind {
            PasteIssueKind::Reference { choices } => {
                let mut items = vec!["(leave empty)".to_owned()];
                items.extend(choices.iter().map(|(_, name)| short_text(name, 40)));
                let combo_doc = doc_for_choice.clone();
                let combo = form.add(
                    ComboBox::new()
                        .accessible_name(format!("{} row {}", issue.column_label, issue.row + 1))
                        .style(ComboStyle::DropDownList)
                        .items(items)
                        .selected(0)
                        .bounds(field_x, cursor_y, field_width, 21)
                        .on_change(move |row| {
                            Msg::Editor(EditorMsg::GridPasteChoice {
                                doc: combo_doc.clone(),
                                issue: issue_index,
                                choice: row.unwrap_or(0),
                            })
                        }),
                );
                combos.push((issue_index, combo));
                cursor_y += 26;
            }
            PasteIssueKind::BadValue { .. } => cursor_y += 19,
        }
    }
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
    GridPasteDialog {
        form: form_id,
        doc,
        choices: vec![0; plan.issues.len()],
        combos,
        plan,
    }
}

/// The review dialog's reference picker chose an entry.
pub(crate) fn handle_paste_choice(app: &mut App, doc: DocKey, issue: usize, choice: usize) {
    let Some(dialog) = app.grid_paste_dialog.as_mut() else {
        return;
    };
    if dialog.doc != doc {
        return;
    }
    if let Some(slot) = dialog.choices.get_mut(issue) {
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
        status::set_message(ui, app.status, "Paste cancelled".to_owned());
        return;
    }
    let doc = dialog.doc.clone();
    let plan = dialog.plan;
    apply_paste_plan(app, ui, &doc, plan, &dialog.choices);
}
