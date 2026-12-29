//! Reloading the open project from disk after Git operations (branch switch,
//! pull, conflict resolution, abort merge and Discard Changes).

use std::sync::Arc;

use bevel::Ui;
use eostudio_core::edit::UndoStack;
use eostudio_core::index::RefIndex;
use eostudio_core::project::{NativeFs, Project};

use crate::app::{App, OpenProject};
use crate::bitmap_source::AppBitmapSource;
use crate::documents::{self, DocKey};
use crate::msg::Msg;
use crate::shell::status;

/// The repository-relative path owned by an open project document, when it maps to one file.
pub(crate) fn document_repo_path(project: Option<&Project>, key: &DocKey) -> Option<String> {
    match key {
        DocKey::Record { table, key } => Some(format!("{table}/{key}.toml")),
        DocKey::Map(key) => Some(format!("maps/{key}.toml")),
        DocKey::Quest(key) => project
            .and_then(|project| project.quests.get(key))
            .map(|source| format!("quests/{key}.{}", source.dialect.extension())),
        DocKey::Text(file) => Some(format!("client/{file}")),
        DocKey::Formulas => Some("formulas.toml".to_owned()),
        DocKey::Schema(table) => Some(format!("schema/{table}.toml")),
        DocKey::GuiScreen(screen) => Some(format!("gui/screens/{screen}.toml")),
        DocKey::GuiTheme => Some("gui/theme.toml".to_owned()),
        DocKey::GuiMessages => Some("gui/messages.toml".to_owned()),
        _ => None,
    }
}

/// Whether a file at `path` is owned by document `key` (used by the watcher
/// to collect external changes and reload notices for open tabs).
pub(crate) fn document_owns_path(project: Option<&Project>, key: &DocKey, path: &str) -> bool {
    if let Some(owned) = document_repo_path(project, key) {
        return owned == path;
    }
    match key {
        DocKey::Gfx(file) | DocKey::GfxSheet { file, .. } | DocKey::GfxPaint { file, .. } => {
            path.starts_with(&format!("gfx/{file}/"))
        }
        _ => false,
    }
}

/// Whether a document belongs to a project path that a save must not write.
pub(crate) fn document_is_excluded(
    project: Option<&Project>,
    key: &DocKey,
    excluded: &std::collections::BTreeSet<String>,
) -> bool {
    if let Some(path) = document_repo_path(project, key) {
        return excluded.contains(&path);
    }
    match key {
        DocKey::Gfx(file) | DocKey::GfxSheet { file, .. } | DocKey::GfxPaint { file, .. } => {
            let prefix = format!("gfx/{file}/");
            excluded.iter().any(|path| path.starts_with(&prefix))
        }
        _ => false,
    }
}

/// Loads the project from disk again and refreshes the model, problems and all
/// open tabs so they match the files on disk. Broken records (for example a
/// file with merge conflict markers) load as Problems entries instead of
/// failing the reload. Returns `false` and leaves the in-memory project
/// untouched only when `eostudio.toml` or a schema cannot be read.
pub(crate) fn reload_project_from_disk(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    let Some(path) = app.open.as_ref().map(|open| open.path.clone()) else {
        return false;
    };
    let root = path.to_string_lossy().into_owned();
    let project = match Project::load(&NativeFs, &root) {
        Ok(project) => project,
        Err(error) => {
            app.log_output(
                ui,
                format!("Could not reload the project from disk: {error}"),
            );
            return false;
        }
    };
    let refs = RefIndex::build(&project);
    let bitmaps = AppBitmapSource::new(Arc::new(NativeFs), root.clone());
    if let Some(schema) = project.map_schema().cloned() {
        bitmaps.set_map_schema(schema);
    }
    bitmaps.set_client_tables(&project.client_tables);
    let problems = crate::app::validate_with_source(&project, &refs, Some(&bitmaps));

    // Drop any in-flight build result, Changed on Disk dialog or pending
    // continuation tied to the project state being replaced.
    app.after_project_reloaded(ui);
    app.watch.detach();
    app.git.pull_notice = None;
    app.bitmaps_tables_generation = project.client_tables_generation();
    app.open = Some(OpenProject {
        path: path.clone(),
        project: Arc::new(project),
        refs: Arc::new(refs),
        problems: problems.clone(),
        linkable: eostudio_core::link::LinkableSummary::default(),
        load_ms: 0,
        validate_ms: 0,
    });
    app.project_undo = UndoStack::new();
    app.bitmaps = Some(bitmaps);
    app.ref_project_loaded(ui);

    // Drop undo history and dirty markers for every tab before rebuilding.
    for document in &mut app.documents {
        document.undo = UndoStack::new();
        document.save_point = document.undo.save_point();
        document.save_cursor = 0;
        document.gui_history.clear();
        document.gui_save_point = document.gui_history.save_point();
        document.dirty = false;
        let panel = document.panel;
        ui.set_panel_dirty(panel, false);
    }

    // Close project documents whose item no longer exists on this branch/disk.
    let unavailable: Vec<usize> = app
        .documents
        .iter()
        .enumerate()
        .filter(|(_, document)| {
            !matches!(
                document.key,
                DocKey::GitDiff { .. } | DocKey::GitHistory { .. } | DocKey::LossReport
            ) && !documents::document_key_available(
                app.open.as_ref().map(|open| open.project.as_ref()).unwrap(),
                &document.key,
            )
        })
        .map(|(index, _)| index)
        .collect();
    for index in unavailable.into_iter().rev() {
        let document = app.documents.remove(index);
        ui.remove_panel(document.panel);
    }

    crate::quest_doc::reset_all_to_project(app, ui);
    if let Some(open) = app.open.as_ref() {
        let project = open.project.clone();
        for document in &mut app.documents {
            if let Some(formula) = document.formula.as_mut() {
                crate::formula_doc::refresh_formula_doc(ui, formula, &project);
            }
        }
        app.tree
            .attach_tooltip_project(&open.project, &open.refs, app.bitmaps.clone());
    }

    app.apply_project_effects(ui, &[]);
    app.load_problems(ui, problems, 0, 0);
    app.refresh_linkable_numbers_background(ui, true);

    let schema_docs: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| matches!(document.key, DocKey::Schema(_)))
        .map(|document| document.key.clone())
        .collect();
    for key in schema_docs {
        crate::schema_doc::refresh_schema_doc(app, ui, &key);
    }
    let gfx_docs: Vec<DocKey> = app
        .documents
        .iter()
        .filter(|document| {
            matches!(
                document.key,
                DocKey::Gfx(_) | DocKey::GfxSheet { .. } | DocKey::GfxPaint { .. }
            )
        })
        .map(|document| document.key.clone())
        .collect();
    for key in gfx_docs {
        app.refresh_gfx_doc(ui, &key);
    }

    app.watch.attach(ui, &path);
    app.refresh_search_after_revision(ui);
    app.find_project_revision_changed(ui);
    true
}

/// Discards all unsaved in-app edits by reloading the project and its tabs from disk.
pub(crate) fn discard_unsaved_changes(app: &mut App, ui: &mut Ui<Msg>) -> bool {
    if app.open.is_none() {
        return false;
    }
    if !reload_project_from_disk(app, ui) {
        status::set_message(ui, app.status, "Could not discard changes");
        return false;
    }
    status::set_message(ui, app.status, "Discarded unsaved changes");
    app.log_output(ui, "Discarded unsaved changes".to_owned());
    true
}
