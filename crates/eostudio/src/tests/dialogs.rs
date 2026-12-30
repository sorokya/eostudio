//! General dialog layout regression: every app dialog's direct children stay
//! inside its client area at the normal and the large UI font.

use super::harness::*;

use std::cell::RefCell;

use crate::msg::{
    CoordPickerMsg, DocumentMsg, EditorMsg, FormulaMsg, GfxMsg, GitMsg, HelpDocMsg, MapMsg,
    PaintLayerAction, PaintMsg, QuestMsg, RecoveryMsg, SchemaMsg, TreeAction, TreeMsg, ViewMsg,
};
use bevel::{Button, FormId, ModalResult};

thread_local! {
    static LAYOUT_FAILURES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn map_key_of(project: &Project, record: &Record, field: &str) -> Option<Key> {
    match record.get(field)? {
        Value::Ref(RefValue::Key(key)) if project.map_documents.contains_key(key) => {
            Some(key.clone())
        }
        Value::Int(id) if *id > 0 => u32::try_from(*id)
            .ok()
            .and_then(|id| project.lock.table("maps").and_then(|lock| lock.key_of(id)))
            .filter(|key| project.map_documents.contains_key(key.as_str()))
            .cloned(),
        Value::Ref(RefValue::Dangling(id)) => project
            .lock
            .table("maps")
            .and_then(|lock| lock.key_of(*id))
            .filter(|key| project.map_documents.contains_key(key.as_str()))
            .cloned(),
        _ => None,
    }
}

fn find_teleport_with_map(project: &Project) -> Key {
    let items = project.tables.get("items").expect("items table");
    let in_bounds = |record: &Record| -> bool {
        let Some(map_key) = map_key_of(project, record, "spec1") else {
            return false;
        };
        let Some(map) = project.map_documents.get(&map_key) else {
            return false;
        };
        let (Some(Value::Int(x)), Some(Value::Int(y))) = (record.get("spec2"), record.get("spec3"))
        else {
            return false;
        };
        let schema = project.map_schema().expect("maps schema");
        *x >= 0
            && *y >= 0
            && *x <= i64::from(map_width(map, schema))
            && *y <= i64::from(map_height(map, schema))
    };
    m47_v1_sorted_keys(project, "items")
        .into_iter()
        .find(|key| {
            let record = &items[key];
            matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Teleport")
                && in_bounds(record)
        })
        .or_else(|| {
            m47_v1_sorted_keys(project, "items")
                .into_iter()
                .find(|key| {
                    let record = &items[key];
                    matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Teleport")
                        && map_key_of(project, record, "spec1").is_some()
                })
        })
        .expect("a teleport item")
}

fn open_gfx_and_select(h: &mut Harness<App>, file: &str, entry_id: u32) -> DocKey {
    let doc = DocKey::Gfx(file.to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(h);
    let entry_index = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        .and_then(|gfx| gfx.entries.iter().position(|entry| entry.id == entry_id))
        .expect("graphics entry");
    h.send(Msg::Gfx(GfxMsg::DocSelect {
        doc: doc.clone(),
        row: entry_index,
    }));
    settle(h);
    doc
}

fn schema_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::schema_doc::SchemaDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema document open")
}

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

fn dialog_form_by_button(h: &mut Harness<App>, label: &str, caption: &str) -> FormId {
    let main = h.app().form;
    h.widgets::<Button<Msg>>()
        .into_iter()
        .find_map(|button| {
            let form = h.ui().form_of(button)?;
            (form != main
                && h.widget_rect(button).is_some()
                && h.ui()[button].caption().replace('&', "") == caption)
                .then_some(form)
        })
        .unwrap_or_else(|| panic!("{label}: visible {caption:?} button in a dialog"))
}

fn check_dialog(h: &mut Harness<App>, label: &str, form: FormId) {
    settle(h);
    let client = h
        .form_client_rect(form)
        .unwrap_or_else(|| panic!("{label}: dialog form has a client rect"));
    let children = h.ui().form_child_rects(form);
    assert!(
        !children.is_empty(),
        "{label}: dialog has visible direct children"
    );
    let mut bad = Vec::new();
    for (name, rect) in &children {
        if rect.x < 0 || rect.y < 0 || rect.right() > client.width || rect.bottom() > client.height
        {
            bad.push(format!(
                "{name:?} {rect:?} outside client {}x{} ({client:?})",
                client.width, client.height
            ));
        }
    }
    let full_bleed_content = children.iter().any(|(_, rect)| {
        rect.bottom() >= client.height - 1
            && rect.width >= client.width - 2
            && rect.height >= client.height / 2
    });
    if !full_bleed_content
        && let Some((lowest_name, lowest)) = children.iter().max_by_key(|(_, rect)| rect.bottom())
    {
        let gap = client.height - lowest.bottom();
        if !(8..=16).contains(&gap) {
            bad.push(format!(
                "lowest control {lowest_name:?} {lowest:?} has {gap} px below it, expected 8..=16 (client {}x{})",
                client.width, client.height
            ));
        }
    }
    if !bad.is_empty() {
        let message = format!(
            "{label}: dialog children outside the client area or badly margined:\n  {}",
            bad.join("\n  ")
        );
        eprintln!("{message}");
        LAYOUT_FAILURES.with(|failures| failures.borrow_mut().push(message));
    }
}

fn check_and_escape(h: &mut Harness<App>, _label: &str) {
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(h);
}

fn open_with_menu(
    h: &mut Harness<App>,
    label: &str,
    message: MenuMsg,
    form_of: impl Fn(&App) -> Option<FormId>,
) {
    h.send(Msg::Menu(message));
    let form = form_of(h.app()).unwrap_or_else(|| panic!("{label}: dialog state was not recorded"));
    check_dialog(h, label, form);
    check_and_escape(h, label);
    assert!(
        form_of(h.app()).is_none(),
        "{label}: dialog state is cleared after Escape"
    );
}

fn wait_until(h: &mut Harness<App>, label: &str, mut ready: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        while h.wait_for_message(Duration::ZERO) {}
        if ready(h.app()) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn git_ok(dir: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Dialog Test")
        .env("GIT_AUTHOR_EMAIL", "dialogs@example.test")
        .env("GIT_COMMITTER_NAME", "Dialog Test")
        .env("GIT_COMMITTER_EMAIL", "dialogs@example.test")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05+0000")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05+0000")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write_small_project(dir: &Path) {
    fs::create_dir_all(dir).expect("project dir");
    let mut project = Project::from_preset("0.3.x", "Dialog Test Project").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = eostudio_core::project::blank_record(&schema);
    record.insert("name".into(), Value::Str("Wooden Sword".to_owned()));
    let key = Key::new("wooden_sword").expect("key");
    project.insert_record("items", key.clone(), record);
    project
        .lock
        .insert_if_missing("items", key, 1)
        .expect("lock id");
    project.mark_lock_dirty();
    project
        .save(&NativeFs, &dir.to_string_lossy())
        .expect("save small project");
}

fn exercise_start_dialogs(font: Option<bevel::Font>) {
    let temp = TempDir::new("dialogs-start");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    if let Some(font) = font {
        h.ui().set_font(font);
    }
    settle(&mut h);

    h.send(Msg::Menu(MenuMsg::OpenProject));
    let form = h
        .app()
        .open_dialog_form
        .expect("Open Project dialog opens without a project");
    check_dialog(&mut h, "Open Project (start)", form);
    check_and_escape(&mut h, "Open Project (start)");
    assert!(h.app().open_dialog_form.is_none());

    h.send(Msg::Menu(MenuMsg::NewProject));
    let form = h
        .app()
        .new_project_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("New Project dialog opens without a project");
    check_dialog(&mut h, "New Project (start)", form);
    check_and_escape(&mut h, "New Project (start)");
    assert!(h.app().new_project_dialog.is_none());

    h.send(Msg::Menu(MenuMsg::ImportProject));
    let form = h
        .app()
        .import_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Import dialog opens without a project");
    check_dialog(&mut h, "Import Project Data (start)", form);
    check_and_escape(&mut h, "Import Project Data (start)");
    assert!(h.app().import_dialog.is_none());
}

fn exercise_git_dialogs(label: &str, font: Option<bevel::Font>) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    write_small_project(&project_dir);
    git_ok(&project_dir, &["init", "-b", "main"]);
    git_ok(&project_dir, &["config", "core.autocrlf", "false"]);
    git_ok(&project_dir, &["config", "user.name", "Dialog Test"]);
    git_ok(
        &project_dir,
        &["config", "user.email", "dialogs@example.test"],
    );
    git_ok(&project_dir, &["add", "-A"]);
    git_ok(&project_dir, &["commit", "-m", "base"]);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    wait_until(&mut h, "project open", |app| app.open.is_some());
    if let Some(font) = font {
        h.ui().set_font(font);
    }
    settle(&mut h);
    wait_until(&mut h, "git status", |app| {
        app.git.repo_root.is_some() && app.git.status_task.is_none()
    });

    h.send(Msg::Menu(MenuMsg::GitNewBranch));
    settle(&mut h);
    let form = h
        .app()
        .git
        .dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("New Branch dialog opens");
    check_dialog(&mut h, "New Branch", form);
    check_and_escape(&mut h, "New Branch");
    assert!(h.app().git.dialog.is_none());

    h.send(Msg::Menu(MenuMsg::GitSwitchBranch));
    settle(&mut h);
    let form = h
        .app()
        .git
        .dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Switch Branch dialog opens");
    check_dialog(&mut h, "Switch Branch", form);
    check_and_escape(&mut h, "Switch Branch");
    assert!(h.app().git.dialog.is_none());

    let doc = m47_v1_open_record(&mut h, "items", &Key::new("wooden_sword").expect("key"));
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Changed Sword".to_owned(),
        coalesce: false,
    }));
    settle(&mut h);
    h.send(Msg::Git(GitMsg::CommitMessage("change".to_owned())));
    h.send(Msg::Git(GitMsg::Commit));
    settle(&mut h);
    let form = h
        .app()
        .git
        .confirm_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Git confirmation dialog opens");
    check_dialog(&mut h, "Git confirmation", form);
    check_and_escape(&mut h, "Git confirmation");
    assert!(h.app().git.confirm_dialog.is_none());
}

fn exercise_recovery_dialog(label: &str, font: Option<bevel::Font>) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    write_small_project(&project_dir);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    wait_until(&mut h, "project open", |app| app.open.is_some());
    let doc = m47_v1_open_record(&mut h, "items", &Key::new("wooden_sword").expect("key"));
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Unsaved Sword".to_owned(),
        coalesce: false,
    }));
    settle(&mut h);
    crate::recovery::snapshot_now_for_test(h.app()).expect("recovery snapshot");
    h.send(Msg::Recovery(RecoveryMsg::CrashForTest));
    settle(&mut h);
    drop(h);
    drop(hooks);

    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    wait_until(&mut h, "project open with recovery offer", |app| {
        app.open.is_some() && app.recovery_has_offer()
    });
    if let Some(font) = font {
        h.ui().set_font(font);
    }
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "Recover Unsaved Work", "Restore");
    check_dialog(&mut h, "Recover Unsaved Work", form);
    check_and_escape(&mut h, "Recover Unsaved Work");
    assert!(!h.app().recovery_has_offer());
    drop(h);
    drop(hooks);
}

fn exercise_project_dialogs(label: &str, font: Option<bevel::Font>) -> bool {
    let Some((mut h, _temp, _hooks, project)) = open_review_project(label, 1024, 768) else {
        return false;
    };
    if let Some(font) = font {
        h.ui().set_font(font);
    }
    settle(&mut h);

    // About and Help.
    h.send(Msg::Help(HelpMsg::About));
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "About", "OK");
    check_dialog(&mut h, "About", form);
    check_and_escape(&mut h, "About");

    h.send(Msg::Help(HelpMsg::Help));
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "Help", "Close");
    check_dialog(&mut h, "Help", form);
    check_and_escape(&mut h, "Help");

    // Project workflow dialogs.
    open_with_menu(&mut h, "Open Project", MenuMsg::OpenProject, |app| {
        app.open_dialog_form
    });
    open_with_menu(&mut h, "New Project", MenuMsg::NewProject, |app| {
        app.new_project_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(
        &mut h,
        "Import Project Data",
        MenuMsg::ImportProject,
        |app| app.import_dialog.as_ref().map(|dialog| dialog.form),
    );
    open_with_menu(&mut h, "Export Project", MenuMsg::ExportProject(0), |app| {
        app.export_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(&mut h, "Export Interface", MenuMsg::ExportGui, |app| {
        app.gui_export_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(&mut h, "Build Project", MenuMsg::BuildProject, |app| {
        app.build_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(&mut h, "Manage Targets", MenuMsg::ManageTargets, |app| {
        app.targets_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(&mut h, "Options", MenuMsg::Options, |app| {
        app.settings_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(&mut h, "Update Schemas", MenuMsg::UpdateSchemas, |app| {
        app.schema_update_dialog.as_ref().map(|dialog| dialog.form)
    });
    open_with_menu(
        &mut h,
        "Bulk Edit",
        MenuMsg::BulkEdit("items".to_owned()),
        |app| app.bulk_edit_dialog.as_ref().map(|dialog| dialog.form),
    );

    // Tree dialogs: delete, rename key, new map/quest/help, rename graphics.
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("record:items:{}", item_key.as_str()),
    }));
    settle(&mut h);
    let form = h
        .app()
        .delete_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Delete dialog opens");
    check_dialog(&mut h, "Delete", form);
    check_and_escape(&mut h, "Delete");
    assert!(h.app().delete_dialog.is_none());

    let map_key = m47_v1_sorted_keys(&project, "maps")
        .into_iter()
        .next()
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("map:{}", map_key.as_str()),
    }));
    settle(&mut h);
    let form = h
        .app()
        .rename_key_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Rename key dialog opens");
    check_dialog(&mut h, "Rename key", form);
    check_and_escape(&mut h, "Rename key");
    assert!(h.app().rename_key_dialog.is_none());

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:maps".to_owned(),
    }));
    settle(&mut h);
    let form = h
        .app()
        .new_map_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("New Map dialog opens");
    check_dialog(&mut h, "New Map", form);
    check_and_escape(&mut h, "New Map");

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:quests".to_owned(),
    }));
    settle(&mut h);
    let form = h
        .app()
        .new_quest_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("New Quest dialog opens");
    check_dialog(&mut h, "New Quest", form);
    check_and_escape(&mut h, "New Quest");

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:help".to_owned(),
    }));
    settle(&mut h);
    let form = h
        .app()
        .new_help_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("New Help Page dialog opens");
    check_dialog(&mut h, "New Help Page", form);
    check_and_escape(&mut h, "New Help Page");

    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameGfx,
        node_key: "gfx:gfx024".to_owned(),
    }));
    settle(&mut h);
    assert!(h.app().rename_gfx_number.is_some());
    let form = dialog_form_by_button(&mut h, "Rename library", "Cancel");
    check_dialog(&mut h, "Rename library", form);
    check_and_escape(&mut h, "Rename library");
    assert!(h.app().rename_gfx_number.is_none());

    // Open Documents confirmation for more than ten selected tree rows.
    let tree = h.app().project_tree;
    let item_table = h.ui()[tree].find("table:items").expect("items tree node");
    h.send(Msg::Tree(TreeMsg::Expand(item_table)));
    settle(&mut h);
    let selected: Vec<(bevel::NodeId, String)> = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .take(11)
        .filter_map(|key| {
            let node_key = format!("record:items:{}", key.as_str());
            h.ui()[tree].find(&node_key).map(|node| (node, node_key))
        })
        .collect();
    assert!(
        selected.len() > 10,
        "eleven item rows are loaded in the tree: {}",
        selected.len()
    );
    h.ui()[tree].select_many(selected.iter().map(|(node, _)| *node));
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Open,
        node_key: selected[0].1.clone(),
    }));
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "Open Documents", "Open All");
    check_dialog(&mut h, "Open Documents", form);
    check_and_escape(&mut h, "Open Documents");

    // Unsaved-changes prompt from closing a dirty formula document.
    let formulas = DocKey::Formulas;
    h.send(Msg::Document(DocumentMsg::Open(formulas.clone())));
    settle(&mut h);
    let exp_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == formulas)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "exp_to_level")
        })
        .expect("exp_to_level formula");
    h.send(Msg::Formula(FormulaMsg::Select {
        doc: formulas.clone(),
        row: exp_row,
    }));
    h.send(Msg::Formula(FormulaMsg::ExpressionChanged {
        doc: formulas.clone(),
        text: "1".to_owned(),
    }));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::CloseDocument));
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "Unsaved Changes", "Save");
    check_dialog(&mut h, "Unsaved Changes", form);
    check_and_escape(&mut h, "Unsaved Changes");
    h.send(Msg::Formula(FormulaMsg::ResetDefault {
        doc: formulas.clone(),
    }));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Save));
    settle(&mut h);

    // Schema document: Add Field, and the enum users/info dialog.
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    h.send(Msg::Schema(SchemaMsg::AddField {
        doc: schema_doc.clone(),
        name: None,
    }));
    settle(&mut h);
    let form = schema_state(&h, &schema_doc)
        .add_field_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .unwrap_or_else(|| {
            // Some presets start the dialog only through the button.
            panic!("Add Field dialog opens")
        });
    check_dialog(&mut h, "Add Field", form);
    check_and_escape(&mut h, "Add Field");
    assert!(schema_state(&h, &schema_doc).add_field_dialog.is_none());

    let enum_row = schema_state(&h, &schema_doc)
        .enum_names
        .iter()
        .position(|name| name == "ItemType")
        .or_else(|| (!schema_state(&h, &schema_doc).enum_names.is_empty()).then_some(0))
        .expect("items schema offers enums");
    h.send(Msg::Schema(SchemaMsg::SelectEnum {
        doc: schema_doc.clone(),
        row: enum_row,
    }));
    settle(&mut h);
    h.send(Msg::Schema(SchemaMsg::SelectEnumValue {
        doc: schema_doc.clone(),
        row: 0,
    }));
    settle(&mut h);
    h.send(Msg::Schema(SchemaMsg::RemoveEnumValue {
        doc: schema_doc.clone(),
    }));
    settle(&mut h);
    let form = schema_state(&h, &schema_doc)
        .dialog_form
        .expect("enum users/info dialog opens");
    check_dialog(&mut h, "Schema enum dialog", form);
    h.send(Msg::Schema(SchemaMsg::DialogResult {
        doc: schema_doc.clone(),
        result: bevel::ModalResult::Cancel,
    }));
    settle(&mut h);
    assert!(schema_state(&h, &schema_doc).dialog_form.is_none());

    // Help page with a broken link offers to create the missing page.
    let help_doc = DocKey::Text("help/index.txt".to_owned());
    let help_source = project
        .client_files
        .get("help/index.txt")
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .expect("help index source");
    h.send(Msg::Document(DocumentMsg::Open(help_doc.clone())));
    settle(&mut h);
    let sep = if help_source.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let broken = format!("{help_source}{sep}<link nowhere>Missing page\n");
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: help_doc.clone(),
        text: broken,
    }));
    settle(&mut h);
    let link_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == help_doc)
        .and_then(|document| document.help.as_ref())
        .and_then(|help| {
            help.preview
                .iter()
                .position(|line| line.link.as_deref() == Some("nowhere"))
        })
        .expect("broken help link preview row");
    h.send(Msg::HelpDoc(HelpDocMsg::PreviewClick {
        doc: help_doc.clone(),
        x: 60,
        y: 4 + link_row as i32 * 14 + 2,
    }));
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "Missing Help Page", "Cancel");
    check_dialog(&mut h, "Missing Help Page", form);
    check_and_escape(&mut h, "Missing Help Page");
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: help_doc.clone(),
        text: help_source,
    }));
    settle(&mut h);

    // Quest dialogs: translation report, state references and rename.
    let quest_key = project
        .quests
        .iter()
        .find_map(|(key, source)| {
            let dialect = match source.dialect {
                eostudio_core::project::QuestDialect::Original => eostudio_quest::Dialect::Original,
                eostudio_core::project::QuestDialect::EoPlus => eostudio_quest::Dialect::EoPlus,
            };
            let parsed = eostudio_quest::parse(&source.text, dialect);
            (!parsed.ast.states.is_empty()).then(|| key.clone())
        })
        .expect("a quest with a state");
    let quest_doc = DocKey::Quest(quest_key);
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    settle(&mut h);
    let (memo, state_offset) = {
        let quest = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == quest_doc)
            .and_then(|document| document.quest.as_ref())
            .expect("quest document opened");
        let state = quest
            .analysis
            .parsed
            .ast
            .states
            .first()
            .expect("quest state");
        let offset = state.name_span.start + 1;
        (quest.memo, offset)
    };
    h.focus_widget(memo);
    h.ui()[memo].set_caret_byte(state_offset);
    settle(&mut h);

    h.send(Msg::Quest(QuestMsg::TranslateRequest {
        doc: quest_doc.clone(),
    }));
    settle(&mut h);
    let form = h
        .app()
        .quest_translate_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Quest translation dialog opens");
    check_dialog(&mut h, "Quest translation", form);
    check_and_escape(&mut h, "Quest translation");
    assert!(h.app().quest_translate_dialog.is_none());

    h.send(Msg::Quest(QuestMsg::FindReferences {
        doc: quest_doc.clone(),
        offset: None,
    }));
    settle(&mut h);
    let form = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == quest_doc)
        .and_then(|document| document.quest.as_ref())
        .and_then(|quest| quest.reference_list.as_ref())
        .map(|list| list.form)
        .expect("Quest reference list opens");
    check_dialog(&mut h, "Quest reference list", form);
    check_and_escape(&mut h, "Quest reference list");

    h.send(Msg::Quest(QuestMsg::RenameState {
        doc: quest_doc.clone(),
        offset: None,
    }));
    settle(&mut h);
    let form = dialog_form_by_button(&mut h, "Quest rename state", "Cancel");
    check_dialog(&mut h, "Quest rename state", form);
    check_and_escape(&mut h, "Quest rename state");

    // Coordinate picker from a teleport item's map field.
    let teleport_key = find_teleport_with_map(&project);
    let item_doc = m47_v1_open_record(&mut h, "items", &teleport_key);
    settle(&mut h);
    if let Some(index) = w2_editor(&h, &item_doc)
        .tab_captions()
        .iter()
        .position(|caption| caption == "General")
    {
        h.send(Msg::Editor(EditorMsg::TabSelected {
            doc: item_doc.clone(),
            index,
        }));
        settle(&mut h);
    }
    h.send(Msg::Editor(EditorMsg::PickOnMap {
        doc: item_doc.clone(),
        map_path: FieldPath::new("spec1"),
        x_path: FieldPath::new("spec2"),
        y_path: FieldPath::new("spec3"),
        master_list: None,
        x_bounds: (0, eostudio_core::schema::EO_SHORT_MAX),
        y_bounds: (0, eostudio_core::schema::EO_SHORT_MAX),
        refresh_path: None,
    }));
    settle(&mut h);
    let form = h
        .app()
        .coord_picker
        .as_ref()
        .map(|picker| picker.form)
        .expect("coordinate picker opens");
    check_dialog(&mut h, "Coordinate picker", form);
    h.send(Msg::CoordPicker(CoordPickerMsg::Result(
        ModalResult::Cancel,
    )));
    settle(&mut h);
    assert!(h.app().coord_picker.is_none());

    // Preview Outfit dialog beside the item preview.
    h.send(Msg::Preview(crate::msg::PreviewMsg::ItemOutfitOpen {
        doc: item_doc.clone(),
    }));
    settle(&mut h);
    let form = h
        .app()
        .outfit_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Preview Outfit dialog opens");
    check_dialog(&mut h, "Preview Outfit", form);
    check_and_escape(&mut h, "Preview Outfit");
    assert!(h.app().outfit_dialog.is_none());

    // Compare With record picker for the open record.
    h.send(Msg::Compare(crate::msg::CompareMsg::PickFromDocument(
        item_doc.clone(),
    )));
    settle(&mut h);
    let form = h
        .app()
        .compare_pick
        .as_ref()
        .map(|picker| picker.form)
        .expect("Compare With dialog opens");
    check_dialog(&mut h, "Compare With", form);
    check_and_escape(&mut h, "Compare With");
    assert!(h.app().compare_pick.is_none());

    // Smart graphic picker from an item's graphic field.
    let graphic_item = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    let graphic_doc = m47_v1_open_record(&mut h, "items", &graphic_item);
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: graphic_doc.clone(),
        path: FieldPath::new("graphic_id"),
    }));
    settle(&mut h);
    let form = h
        .app()
        .gfx_picker
        .as_ref()
        .map(|picker| picker.form)
        .expect("graphic picker opens");
    check_dialog(&mut h, "Graphic picker", form);
    h.send(Msg::Gfx(GfxMsg::PickerResult(ModalResult::Cancel)));
    settle(&mut h);
    assert!(h.app().gfx_picker.is_none());

    // Skill master: fixed reference-list modal and spreadsheet paste review.
    let master_key = project
        .tables
        .get("skill_masters")
        .and_then(|records| {
            m47_v1_sorted_keys(&project, "skill_masters")
                .into_iter()
                .find(|key| {
                    matches!(
                        records.get(key).and_then(|record| record.get("skills")),
                        Some(Value::List(rows)) if !rows.is_empty()
                    )
                })
                .or_else(|| {
                    records
                        .keys()
                        .next()
                        .cloned()
                        .filter(|key| records[key].get("skills").is_some())
                })
        })
        .expect("a skill master record with skills");
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::OpenRefList {
        doc: master_doc.clone(),
        list_path: FieldPath::new("skills"),
        field_name: "skill_requirements".to_owned(),
        row: 0,
    }));
    settle(&mut h);
    let form = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.ref_list_modal.as_ref())
        .map(|modal| modal.form)
        .expect("fixed reference-list modal opens");
    check_dialog(&mut h, "Required spells modal", form);
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: ModalResult::Cancel,
    }));
    settle(&mut h);

    let (paste_grid, paste_col) = {
        let editor = w2_editor(&h, &master_doc);
        let binding = editor
            .grids
            .get(&FieldPath::new("skills"))
            .expect("skills grid");
        let col = binding
            .columns
            .iter()
            .position(|column| column.reference && column.computed.is_none())
            .or_else(|| {
                binding.columns.iter().position(|column| {
                    matches!(column.ty, FieldType::Int { .. }) && column.computed.is_none()
                })
            })
            .expect("a pasteable skills column");
        (binding.grid, col)
    };
    h.set_clipboard("No Such Spell At All");
    h.ui()[paste_grid].select(Some((0, paste_col)));
    h.focus_widget(paste_grid);
    h.send(Msg::Menu(MenuMsg::Paste));
    settle(&mut h);
    let form = h
        .app()
        .grid_paste_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("spreadsheet paste review opens");
    check_dialog(&mut h, "Paste from Spreadsheet", form);
    h.send(Msg::Editor(EditorMsg::GridPasteResult {
        doc: master_doc.clone(),
        result: ModalResult::Cancel,
    }));
    settle(&mut h);

    // Map dialogs: brush shape, resize confirmation, return warp.
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map_doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    h.send(Msg::View(ViewMsg::OpenBrushShapeEditor));
    settle(&mut h);
    let form = h
        .app()
        .brush_shape_dialog
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("brush shape dialog opens");
    check_dialog(&mut h, "Brush Shape", form);
    check_and_escape(&mut h, "Brush Shape");
    assert!(h.app().brush_shape_dialog.is_none());

    let size = h
        .app()
        .properties_dock
        .as_ref()
        .and_then(|props| props.size.as_ref())
        .map(|size| (size.width, size.height))
        .expect("map properties size widgets");
    let (width_spin, height_spin) = size;
    h.ui()[width_spin].set_value(2);
    h.ui()[height_spin].set_value(2);
    h.send(Msg::Map(MapMsg::ResizeRequest {
        doc: map_doc.clone(),
    }));
    settle(&mut h);
    let form = h.app().map_resize_dialog.expect("Resize Map dialog opens");
    check_dialog(&mut h, "Resize Map", form);
    check_and_escape(&mut h, "Resize Map");
    assert!(h.app().map_resize_dialog.is_none());

    let (warp_map, tile, _dest, _dest_tile) = find_visible_warp(&project).expect("a map warp");
    let warp_doc = m47_v1_open_map(&mut h, &warp_map);
    settle(&mut h);
    // The early requests write return warps directly; once every nearby
    // return tile is occupied, the next request asks before replacing one.
    for _ in 0..8 {
        h.send(Msg::Map(MapMsg::CreateReturnWarp {
            doc: warp_doc.clone(),
            tile,
        }));
        settle(&mut h);
        if h.app().pending_return_warp.is_some() {
            break;
        }
    }
    let form = h
        .app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("Create Return Warp dialog opens");
    check_dialog(&mut h, "Create Return Warp", form);
    check_and_escape(&mut h, "Create Return Warp");
    assert!(h.app().pending_return_warp.is_none());

    // Paint layer rename.
    let paint_file = ["gfx003", "gfx021"]
        .into_iter()
        .find(|file| !project.gfx_ids(file).is_empty())
        .expect("a bitmap graphics library");
    let entry_id = project.gfx_ids(paint_file)[0];
    let paint_doc = DocKey::GfxPaint {
        file: paint_file.to_owned(),
        id: entry_id,
    };
    h.send(Msg::Document(DocumentMsg::Open(paint_doc.clone())));
    settle(&mut h);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: paint_doc.clone(),
        action: PaintLayerAction::Rename,
    }));
    settle(&mut h);
    let form = h
        .app()
        .paint_rename
        .as_ref()
        .map(|dialog| dialog.form)
        .expect("Rename Layer dialog opens");
    check_dialog(&mut h, "Rename Layer", form);
    h.send(Msg::Paint(PaintMsg::RenameResult {
        doc: paint_doc,
        result: ModalResult::Cancel,
    }));
    settle(&mut h);
    assert!(h.app().paint_rename.is_none());

    // Graphics dialogs: Add, Remove, Export folder format, Error, sheet fit
    // and replace confirmation.
    let gfx_entries = eostudio_core::gfx_lib::group_entries("gfx024", &project.gfx_ids("gfx024"));
    if let Some(entry) = gfx_entries.first() {
        let doc = open_gfx_and_select(&mut h, "gfx024", entry.id);
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: doc.clone(),
            action: crate::msg::GfxResourceAction::Add,
        }));
        settle(&mut h);
        let form = h
            .app()
            .gfx_dialog
            .as_ref()
            .map(|dialog| dialog.form())
            .expect("Add Entry dialog opens");
        check_dialog(&mut h, "Add Entry", form);
        h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
        settle(&mut h);
        assert!(h.app().gfx_dialog.is_none());
    }
    if let Some(entry) = gfx_entries.iter().find(|entry| entry.resources.len() > 1) {
        let doc = open_gfx_and_select(&mut h, "gfx024", entry.id);
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: doc.clone(),
            action: crate::msg::GfxResourceAction::Export,
        }));
        settle(&mut h);
        if let Some(form) = h.app().gfx_dialog.as_ref().map(|dialog| dialog.form()) {
            check_dialog(&mut h, "Export folder format", form);
            h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
            settle(&mut h);
        }
    }
    if let Some((_item_key, graphic_id)) = project.tables.get("items").and_then(|items| {
        items
            .iter()
            .find_map(|(key, record)| match record.get("graphic_id") {
                Some(Value::Int(id)) if *id > 0 => Some((key.clone(), *id as u32)),
                _ => None,
            })
    }) {
        let doc = open_gfx_and_select(&mut h, "gfx023", graphic_id);
        h.send(Msg::Gfx(GfxMsg::DocResourceAction {
            doc: doc.clone(),
            action: crate::msg::GfxResourceAction::Remove,
        }));
        settle(&mut h);
        if let Some(form) = h.app().gfx_dialog.as_ref().map(|dialog| dialog.form()) {
            check_dialog(&mut h, "Remove graphic", form);
            h.send(Msg::Gfx(GfxMsg::DialogResult(ModalResult::Cancel)));
            settle(&mut h);
        }
    }
    {
        let owner = h.app().form;
        let form = crate::dialogs::show_gfx_error_dialog(
            h.ui(),
            owner,
            "Graphics Error",
            "The file is neither a PNG nor a BMP image.",
        )
        .form;
        settle(&mut h);
        check_dialog(&mut h, "Graphics Error", form);
        check_and_escape(&mut h, "Graphics Error");
        let sheet_doc = DocKey::GfxSheet {
            file: "gfx021".to_owned(),
            id: 1,
        };
        let form = crate::dialogs::show_gfx_sheet_fit_dialog(
            h.ui(),
            owner,
            sheet_doc,
            "Replace frame",
            "The new image is 10 × 10; this frame is 23 × 23.",
        )
        .form;
        settle(&mut h);
        check_dialog(&mut h, "Sheet fit", form);
        check_and_escape(&mut h, "Sheet fit");
        let entry = eostudio_core::gfx_lib::group_entries("gfx003", &project.gfx_ids("gfx003"))
            .into_iter()
            .next()
            .expect("a tile graphics entry");
        let image = eostudio_egf::bitmap::Rgba8Image::new(2, 2, [1, 2, 3, 255].repeat(4))
            .expect("small image");
        let prepared = crate::dialogs::prepare_gfx_image(
            image,
            "gfx003",
            eostudio_egf::bitmap::BitmapFormat::default_new(),
        );
        let form = crate::dialogs::show_gfx_replace_dialog(
            h.ui(),
            owner,
            &project,
            "gfx003",
            entry.id,
            entry.resources.clone(),
            0,
            PathBuf::from("replacement.png"),
            prepared,
            vec![None],
        )
        .form;
        settle(&mut h);
        check_dialog(&mut h, "Replace graphic", form);
        check_and_escape(&mut h, "Replace graphic");
    }

    // Dialog functions shared by several actions.
    {
        let owner = h.app().form;
        let form = crate::dialogs::build::show_build_blocked_dialog(
            h.ui(),
            owner,
            "Items: record wooden_sword has an invalid field.\nMaps: map_0001 is missing a layer.",
        );
        settle(&mut h);
        check_dialog(&mut h, "Validation Errors", form);
        check_and_escape(&mut h, "Validation Errors");

        let form = crate::dialogs::open_error::show_open_error_dialog(
            h.ui(),
            owner,
            &crate::msg::OpenErrorInfo {
                file: "schema/items.toml".to_owned(),
                line: Some(12),
                reason: "expected a field name".to_owned(),
                message: "schema/items.toml:12: expected a field name".to_owned(),
            },
        );
        settle(&mut h);
        check_dialog(&mut h, "Could Not Open Project", form);
        check_and_escape(&mut h, "Could Not Open Project");

        let form = h.ui().message_box(
            owner,
            "Could not update the schemas.\n\nNo changes were made. See Output for details.",
            "Update Schemas",
            bevel::MessageIcon::Error,
            bevel::MessageButtons::Ok,
            |_| Msg::Help(HelpMsg::MessageBoxClosed),
        );
        settle(&mut h);
        check_dialog(&mut h, "Message box", form);
        check_and_escape(&mut h, "Message box");

        let form = h
            .ui()
            .color_dialog(owner, bevel::Color::new(32, 64, 96, 255), |_| {
                Msg::Help(HelpMsg::MessageBoxClosed)
            });
        settle(&mut h);
        check_dialog(&mut h, "Color dialog", form);
        check_and_escape(&mut h, "Color dialog");

        let dialog = crate::dialogs::changed_on_disk::show_changed_on_disk_dialog(
            h.ui(),
            owner,
            crate::dialogs::changed_on_disk::ChangedOnDiskMode::External,
            "Files changed on disk while this project has unsaved edits.",
            vec![crate::dialogs::changed_on_disk::ChangedOnDiskItem {
                path: "items/wooden_sword.toml".to_owned(),
                display: "Wooden Sword".to_owned(),
                reason: "The file changed on disk.".to_owned(),
                disk_hash: None,
            }],
        );
        settle(&mut h);
        check_dialog(&mut h, "Changed on Disk", dialog.form);
        check_and_escape(&mut h, "Changed on Disk");
    }

    true
}

#[test]
fn all_dialogs_fit_their_client_area_at_normal_and_large_font() {
    for (label, font) in [("normal", None), ("large", Some(large_font()))] {
        if !exercise_project_dialogs(&format!("dialogs-fit-{label}"), font.clone()) {
            eprintln!("skipping all_dialogs_fit: test data is missing");
            return;
        }
        exercise_start_dialogs(font.clone());
        exercise_git_dialogs(&format!("dialogs-git-{label}"), font.clone());
        exercise_recovery_dialog(&format!("dialogs-recovery-{label}"), font);
    }
    LAYOUT_FAILURES.with(|failures| {
        let failures = failures.borrow();
        assert!(
            failures.is_empty(),
            "dialogs with children outside the client area:\n{}",
            failures.join("\n")
        );
    });
}
