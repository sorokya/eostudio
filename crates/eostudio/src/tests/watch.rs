use super::harness::*;

use crate::dialogs::messages::WorkMsg;
use crate::msg::WatchMsg;
use eostudio_core::project::{QuestDialect, QuestSource, blank_record};

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn write_small_project(dir: &Path, items: &[(&str, &str)]) {
    let mut project = Project::from_preset("0.3.x", "Watch Test Project").expect("create preset");
    let schema = project.schema("items").expect("items schema").clone();
    for (index, (name, display)) in items.iter().enumerate() {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str((*display).to_owned()));
        let record_key = key(name);
        project.insert_record("items", record_key.clone(), record);
        project
            .lock
            .insert_if_missing("items", record_key, (index + 1) as u32)
            .expect("lock item id");
    }
    project.mark_lock_dirty();
    project.insert_quest(
        key("intro"),
        QuestSource {
            dialect: QuestDialect::Original,
            text: "state Start\n{\n}\n".to_owned(),
        },
    );
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
}

fn open_watch_fixture(
    label: &str,
    items: &[(&str, &str)],
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    open_watch_fixture_at(label, items, 1100, 720)
}

fn open_watch_fixture_at(
    label: &str,
    items: &[(&str, &str)],
    width: u32,
    height: u32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    open_watch_fixture_prepared(label, items, width, height, |_| {})
}

fn open_watch_fixture_prepared(
    label: &str,
    items: &[(&str, &str)],
    width: u32,
    height: u32,
    prepare: impl FnOnce(&Path),
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    write_small_project(&project_dir, items);
    prepare(&project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, width as i32, height as i32);
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    Some((h, temp, hooks))
}

fn wait_until(
    h: &mut Harness<App>,
    timeout: Duration,
    mut condition: impl FnMut(&App) -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if condition(h.app()) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        let _ = h.wait_for_message(Duration::from_millis(40));
    }
}

fn project_path(h: &Harness<App>, relative: &str) -> PathBuf {
    let root = h.app().open.as_ref().expect("open project").path.clone();
    root.join(relative)
}

fn item_name(h: &Harness<App>, item: &str) -> Option<String> {
    let project = &h.app().open.as_ref()?.project;
    let record = project.tables.get("items")?.get(&key(item))?;
    match record.get("name") {
        Some(Value::Str(name)) => Some(name.clone()),
        _ => None,
    }
}

fn open_record(h: &mut Harness<App>, item: &str) -> DocKey {
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: key(item),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    doc
}

fn dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn wait_dialog_button(h: &mut Harness<App>, caption: &str) -> Handle<Button<Msg>> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(button) = dialog_button(h, caption) {
            return button;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for dialog button `{caption}`"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn changed_on_disk_cancel(h: &mut Harness<App>) -> Handle<Button<Msg>> {
    let form = h
        .app()
        .changed_on_disk_dialog
        .as_ref()
        .expect("Changed on Disk dialog")
        .form;
    let form_rect = h.form_rect(form).expect("Changed on Disk dialog rect");
    let handles = h.widgets::<Button<Msg>>();
    for handle in handles {
        let caption = h.ui()[handle].caption().replace('&', "");
        let rect = h.widget_rect(handle);
        if caption == "Cancel"
            && rect.is_some_and(|rect| {
                rect.x >= form_rect.x
                    && rect.y >= form_rect.y
                    && rect.x + rect.width <= form_rect.x + form_rect.width
                    && rect.y + rect.height <= form_rect.y + form_rect.height
            })
        {
            return handle;
        }
    }
    panic!("Changed on Disk Cancel button");
}

fn wait_for_conflict(h: &mut Harness<App>, path: &str) -> Vec<String> {
    assert!(
        wait_until(h, Duration::from_secs(10), |app| {
            app.changed_on_disk_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.items.iter().any(|item| item.path == path))
        }),
        "Changed on Disk dialog lists {path}"
    );
    let dialog = h
        .app()
        .changed_on_disk_dialog
        .as_ref()
        .expect("Changed on Disk dialog");
    dialog
        .items
        .iter()
        .map(|item| item.display.clone())
        .collect()
}

fn make_studio_edit(h: &mut Harness<App>, doc: &DocKey, name: &str) {
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: name.to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| &document.key == doc)
            .is_some_and(|document| document.dirty),
        "studio edit marks the document dirty"
    );
}

fn replace_record_name(path: &Path, old: &str, new: &str) {
    let text = fs::read_to_string(path).expect("read record file");
    assert!(text.contains(old), "record file has {old:?}: {text}");
    fs::write(path, text.replace(old, new)).expect("write externally edited record");
}

fn record_editor_name_handle(h: &Harness<App>, doc: &DocKey) -> Handle<bevel::Edit<Msg>> {
    let editor = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("open record editor");
    match editor.fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name text binding: {other:?}"),
    }
}

#[test]
fn external_record_edit_reloads_and_deletes_close_clean_document() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture(
        "m10-c-edit-delete",
        &[("sword", "Sword"), ("shield", "Shield")],
    ) else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    assert!(h.app().watch.is_watching(), "watcher is running");
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Sword"));

    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Disk Sword".to_owned()))
        }),
        "external record edit reloaded into the project"
    );
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Disk Sword"));
    let name_handle = record_editor_name_handle(&h, &doc);
    assert_eq!(
        h.ui()[name_handle].text(),
        "Disk Sword",
        "clean open document refreshed silently"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| !document.dirty && document.open),
        "clean document stays open and clean"
    );
    assert!(
        h.app().watch.pending.is_empty(),
        "no pending conflict for a clean document"
    );
    assert!(h.app().watch.reload_count >= 1);

    // External delete removes the record and closes its clean open document.
    fs::remove_file(&path).expect("delete record externally");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            let record_gone = app
                .open
                .as_ref()
                .is_some_and(|open| !open.project.tables["items"].contains_key(&key("sword")));
            let doc_gone = !app.documents.iter().any(|document| document.key == doc);
            record_gone && doc_gone
        }),
        "external delete removes the record and closes its document"
    );
    assert_eq!(item_name(&h, "sword"), None);
    assert_eq!(item_name(&h, "shield").as_deref(), Some("Shield"));
}

#[test]
fn burst_of_external_changes_is_debounced() {
    let items = [
        ("sword", "Sword"),
        ("shield", "Shield"),
        ("helm", "Helm"),
        ("boots", "Boots"),
    ];
    let Some((mut h, _temp, _hooks)) = open_watch_fixture("m10-c-burst", &items) else {
        return;
    };
    let paths: Vec<(PathBuf, &str, String)> = items
        .iter()
        .map(|(key, name)| {
            let path = project_path(&h, &format!("items/{key}.toml"));
            (path, *name, format!("Burst {name}"))
        })
        .collect();
    for (path, old, new) in &paths {
        replace_record_name(path, old, new);
    }
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            let Some(records) = app
                .open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
            else {
                return false;
            };
            items.iter().all(|(item_key, name)| {
                records
                    .get(&key(item_key))
                    .and_then(|record| record.get("name"))
                    == Some(&Value::Str(format!("Burst {name}")))
            })
        }),
        "every file in the burst reloaded"
    );
    assert_eq!(
        h.app().watch.batch_count,
        1,
        "the burst arrives as one debounced watcher batch"
    );
    assert_eq!(h.app().watch.reload_count, 1);
}

#[test]
fn studio_own_saves_are_ignored_by_the_watcher() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture("m10-c-own-save", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Studio Sword");
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let path = project_path(&h, "items/sword.toml");
    let saved = fs::read_to_string(&path).expect("read saved record");
    assert!(
        saved.contains("Studio Sword"),
        "save wrote the studio edit: {saved}"
    );
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.watch.batch_count >= 1
        }),
        "the watcher delivered the save's own event batch"
    );
    assert_eq!(
        h.app().watch.reload_count,
        0,
        "own save does not reload or refresh"
    );
    assert!(h.app().watch.pending.is_empty());
    assert!(
        h.app()
            .output_lines
            .iter()
            .all(|line| !line.starts_with("Reloaded ")),
        "own save logs no external reload"
    );
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.dirty),
        Some(false)
    );
}

#[test]
fn delayed_own_save_events_after_undo_do_not_reload() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("m10-c-own-save-undo", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Saved Sword");
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let path = project_path(&h, "items/sword.toml");
    let saved = fs::read_to_string(&path).expect("read saved record");
    assert!(
        saved.contains("Saved Sword"),
        "save wrote the edit: {saved}"
    );
    let generation = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .project
        .save_generation();
    assert_eq!(generation, 1, "save records a new save generation");

    // Undo the studio edit in memory before the save's watcher events arrive.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        item_name(&h, "sword").as_deref(),
        Some("Sword"),
        "undo reverted the in-memory edit"
    );
    let revision = h
        .app()
        .open
        .as_ref()
        .expect("open project")
        .project
        .revision();
    let reloads = h.app().watch.reload_count;

    // Deliver the delayed own-save event through the watcher injection path.
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["items/sword.toml".to_owned()],
    }));
    let _ = h.render();

    assert_eq!(
        item_name(&h, "sword").as_deref(),
        Some("Sword"),
        "delayed own-save event does not restore the pre-undo file"
    );
    let open = h.app().open.as_ref().expect("open project");
    assert_eq!(
        open.project.revision(),
        revision,
        "model was not modified by the own-save event"
    );
    assert_eq!(
        h.app().watch.reload_count,
        reloads,
        "own-save event does not reload"
    );
    assert!(h.app().watch.pending.is_empty());
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "undone document stays dirty"
    );
    let name_handle = record_editor_name_handle(&h, &doc);
    assert_eq!(h.ui()[name_handle].text(), "Sword");
}

#[test]
fn dirty_document_changed_on_disk_dialog_keep_and_use_disk() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture("m10-c-notice", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Studio Sword");

    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");
    let displays = wait_for_conflict(&mut h, "items/sword.toml");
    assert_eq!(displays, vec!["Studio Sword".to_owned()]);
    assert_eq!(
        item_name(&h, "sword").as_deref(),
        Some("Studio Sword"),
        "external change does not silently overwrite studio edits"
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "r2-files-changed-on-disk.png");

    // Keep Mine keeps the studio edit, leaves the document dirty and closes the dialog.
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(h.app().changed_on_disk_dialog.is_none());
    assert!(h.app().watch.pending.is_empty());
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Studio Sword"));
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.dirty),
        Some(true)
    );

    // Another external change shows the dialog again; Use Disk replaces the studio
    // edit, clears undo/dirty and reloads the document.
    replace_record_name(&path, "Disk Sword", "Disk Reloaded");
    let displays = wait_for_conflict(&mut h, "items/sword.toml");
    assert_eq!(displays, vec!["Studio Sword".to_owned()]);
    let use_disk = wait_dialog_button(&mut h, "Use Disk");
    h.click_widget(use_disk);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            let name_ok = app
                .open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Disk Reloaded".to_owned()));
            let doc_clean = app
                .documents
                .iter()
                .find(|document| document.key == doc)
                .is_some_and(|document| !document.dirty && document.open);
            name_ok && doc_clean
        }),
        "Use Disk applies the external version and clears dirty edits"
    );
    assert!(h.app().changed_on_disk_dialog.is_none());
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Disk Reloaded"));
    let name_handle = record_editor_name_handle(&h, &doc);
    assert_eq!(h.ui()[name_handle].text(), "Disk Reloaded");
    assert!(h.app().watch.pending.is_empty());
    assert!(
        !h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .unwrap()
            .undo
            .can_undo(),
        "Use Disk clears the document undo stack"
    );
}

#[test]
fn bulk_edited_record_without_tab_changed_on_disk_uses_dialog() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture(
        "r2-files-bulk-conflict",
        &[("sword", "Sword"), ("shield", "Shield")],
    ) else {
        return;
    };
    // Bulk edit both item names through the bulk editor (no record tab opens).
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    assert!(h.app().bulk_edit_dialog.is_some(), "bulk editor opens");
    h.send(Msg::Bulk(crate::msg::BulkMsg::SelectAll));
    h.send(Msg::Bulk(crate::msg::BulkMsg::StrText {
        path: FieldPath::new("name"),
        text: "Bulk Sword".to_owned(),
    }));
    h.send(Msg::Bulk(crate::msg::BulkMsg::Apply));
    let _ = h.render();
    assert!(h.app().bulk_edit_dialog.is_none());
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Bulk Sword"));
    assert!(h.app().open.as_ref().unwrap().project.is_dirty());

    // The record has no open tab, but external changes must not silently reload it.
    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");
    let displays = wait_for_conflict(&mut h, "items/sword.toml");
    assert_eq!(displays, vec!["Bulk Sword".to_owned()]);
    assert_eq!(
        item_name(&h, "sword").as_deref(),
        Some("Bulk Sword"),
        "bulk edit survives while the dialog is open"
    );
    let use_disk = wait_dialog_button(&mut h, "Use Disk");
    h.click_widget(use_disk);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Disk Sword".to_owned()))
        }),
        "Use Disk reloads the record without a tab"
    );
    assert_eq!(item_name(&h, "shield").as_deref(), Some("Bulk Sword"));
    assert!(
        !h.app()
            .project_undo
            .undo_command()
            .is_some_and(|command| command.label().contains("sword")),
        "project undo targeting the reloaded record is dropped"
    );
}

#[test]
fn save_with_newer_disk_version_asks_keep_use_or_show_diff() {
    for choice in ["keep", "use", "diff"] {
        let label = format!("r2-files-save-conflict-{choice}");
        let Some((mut h, _temp, _hooks)) = open_watch_fixture(&label, &[("sword", "Sword")]) else {
            return;
        };
        let doc = open_record(&mut h, "sword");
        make_studio_edit(&mut h, &doc, "Mine Sword");
        let path = project_path(&h, "items/sword.toml");
        replace_record_name(&path, "Sword", "Disk Sword");
        h.send(Msg::Menu(MenuMsg::Save));
        let _ = h.render();
        assert!(
            h.app().changed_on_disk_dialog.is_some(),
            "Ctrl+S opens Changed on Disk instead of overwriting"
        );
        let disk_before = fs::read_to_string(&path).expect("disk record");
        assert!(disk_before.contains("Disk Sword"));
        match choice {
            "keep" => {
                let keep = wait_dialog_button(&mut h, "Keep Mine");
                h.click_widget(keep);
                let _ = h.render();
                assert!(h.app().changed_on_disk_dialog.is_none());
                assert_eq!(item_name(&h, "sword").as_deref(), Some("Mine Sword"));
                let disk = fs::read_to_string(&path).expect("saved record");
                assert!(disk.contains("Mine Sword"), "Keep Mine saved mine: {disk}");
                assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
                assert!(
                    !h.app()
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .unwrap()
                        .dirty
                );
            }
            "use" => {
                let use_disk = wait_dialog_button(&mut h, "Use Disk");
                h.click_widget(use_disk);
                assert!(
                    wait_until(&mut h, Duration::from_secs(10), |app| {
                        app.open
                            .as_ref()
                            .and_then(|open| open.project.tables.get("items"))
                            .and_then(|records| records.get(&key("sword")))
                            .and_then(|record| record.get("name"))
                            == Some(&Value::Str("Disk Sword".to_owned()))
                    }),
                    "Use Disk replaces the unsaved edit"
                );
                assert_eq!(item_name(&h, "sword").as_deref(), Some("Disk Sword"));
                let disk = fs::read_to_string(&path).expect("disk record");
                assert_eq!(disk, disk_before, "Use Disk leaves the disk version");
                assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
                let name_handle = record_editor_name_handle(&h, &doc);
                assert_eq!(h.ui()[name_handle].text(), "Disk Sword");
            }
            "diff" => {
                let show = wait_dialog_button(&mut h, "Show Diff");
                h.click_widget(show);
                let _ = h.render();
                let (showing_diff, diff_list, diff_memo) = {
                    let dialog = h
                        .app()
                        .changed_on_disk_dialog
                        .as_ref()
                        .expect("dialog stays open after Show Diff");
                    (dialog.showing_diff, dialog.diff_list, dialog.diff)
                };
                let columns: Vec<String> = h.ui()[diff_list]
                    .columns()
                    .iter()
                    .map(|column| column.caption().to_owned())
                    .collect();
                let rows: Vec<Vec<String>> = (0..h.ui()[diff_list].len())
                    .map(|row| {
                        let item = h.ui()[diff_list].item(row);
                        (0..columns.len())
                            .map(|col| match col {
                                0 => item.caption().to_owned(),
                                col => item.text(col).to_owned(),
                            })
                            .collect()
                    })
                    .collect();
                assert!(showing_diff);
                assert_eq!(columns, vec!["Field", "Mine", "On Disk"]);
                assert!(h.ui()[diff_list].is_visible());
                assert!(!h.ui()[diff_memo].is_visible());
                let all_text: String = rows
                    .iter()
                    .flatten()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(
                    all_text.contains("Disk Sword") && all_text.contains("Mine Sword"),
                    "diff shows both versions: {rows:?}"
                );
                assert!(
                    all_text.contains("Name")
                        && !all_text.contains("graphic_id")
                        && !all_text.contains("name ="),
                    "diff uses schema field labels, not raw TOML keys: {rows:?}"
                );
                let cancel = dialog_button(&mut h, "Cancel").expect("Cancel button");
                h.click_widget(cancel);
                let _ = h.render();
                assert!(h.app().changed_on_disk_dialog.is_none());
                assert_eq!(item_name(&h, "sword").as_deref(), Some("Mine Sword"));
                assert_eq!(
                    fs::read_to_string(&path).expect("disk record"),
                    disk_before,
                    "Cancel saves nothing"
                );
                assert!(h.app().open.as_ref().unwrap().project.is_dirty());
                assert!(
                    h.app()
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .unwrap()
                        .dirty
                );
            }
            _ => unreachable!(),
        }
    }
}

#[test]
fn external_png_change_then_use_disk_reloads_bitmap_undo_and_caches() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project_full("r2-files-png-reload")
    else {
        return;
    };
    let paint_key = DocKey::GfxPaint {
        file: "gfx024".to_owned(),
        id: 1,
    };
    h.send(Msg::Document(DocumentMsg::Open(paint_key.clone())));
    let _ = h.render();
    let _ = h.render();
    let panel_id = paint_key.panel_id();
    let dock = h.app().dock;

    // Make an unsaved paint edit so the document is dirty with undo history.
    let original = {
        let open = h.app().open.as_ref().unwrap();
        let root = open.path.to_string_lossy().into_owned();
        open.project
            .gfx_load_image(&NativeFs, &root, "gfx024", 101)
            .expect("original image")
    };
    let painted_bytes = {
        let mut pixels = original.pixels.clone();
        pixels[0] = 1;
        pixels[1] = 2;
        pixels[2] = 3;
        let image =
            eostudio_egf::bitmap::Rgba8Image::new(original.width, original.height, pixels).unwrap();
        eostudio_egf::png::encode_png(&image).unwrap()
    };
    // Apply through the paint document's own command path so undo/dirty update.
    let before = edit::GfxSnapshot {
        png: {
            let open = h.app().open.as_ref().unwrap();
            let root = open.path.to_string_lossy().into_owned();
            open.project
                .gfx_png_bytes(&NativeFs, &root, "gfx024", 101)
                .unwrap()
        },
        format: original_format(&h),
    };
    let after = edit::GfxSnapshot {
        png: painted_bytes.clone(),
        format: before.format.clone(),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: paint_key.clone(),
        command: Command::SetGfxBitmap {
            file: "gfx024".to_owned(),
            id: 101,
            before: Some(before),
            after: Some(after),
            layers_before: Vec::new(),
        },
        coalesce: false,
    }));
    let _ = h.render();
    assert!(h.app().documents[doc_index(&h, &paint_key)].dirty);
    assert!(h.app().documents[doc_index(&h, &paint_key)].undo.can_undo());
    assert_eq!(h.ui()[dock].is_panel_dirty(&panel_id), Some(true));

    // Another program changes the PNG on disk.
    let path = project_path(&h, "gfx/gfx024/101.png");
    let disk_image = eostudio_egf::bitmap::Rgba8Image::new(
        original.width,
        original.height,
        [10, 200, 30, 255].repeat((original.width * original.height) as usize),
    )
    .unwrap();
    let disk_png = eostudio_egf::png::encode_png(&disk_image).unwrap();
    fs::write(&path, &disk_png).expect("external PNG write");
    let displays = wait_for_conflict(&mut h, "gfx/gfx024/101.png");
    assert!(
        displays.iter().all(|display| !display.contains("gfx024")),
        "graphics item uses a display name: {displays:?}"
    );
    let show = wait_dialog_button(&mut h, "Show Diff");
    h.click_widget(show);
    let _ = h.render();
    let diff_handle = h
        .app()
        .changed_on_disk_dialog
        .as_ref()
        .expect("dialog stays open after Show Diff")
        .diff;
    let diff_text = h.ui()[diff_handle].text().to_owned();
    assert!(
        diff_text.contains("Mine:")
            && diff_text.contains("On Disk:")
            && diff_text.contains("\u{00d7}"),
        "PNG Show Diff explains both images with dimensions and size: {diff_text}"
    );
    assert!(
        diff_text.contains("bytes") && diff_text.contains(&disk_png.len().to_string()),
        "PNG Show Diff includes the on-disk file size: {diff_text}"
    );
    let use_disk = wait_dialog_button(&mut h, "Use Disk");
    h.click_widget(use_disk);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            let doc_clean = app
                .documents
                .iter()
                .find(|document| document.key == paint_key)
                .is_some_and(|document| !document.dirty);
            let bytes_ok = app.open.as_ref().is_some_and(|open| {
                let root = open.path.to_string_lossy().into_owned();
                open.project
                    .gfx_png_bytes(&NativeFs, &root, "gfx024", 101)
                    .ok()
                    == Some(disk_png.clone())
            });
            doc_clean && bytes_ok
        }),
        "Use Disk reloads the external PNG and clears the paint document dirty mark"
    );
    assert!(h.app().changed_on_disk_dialog.is_none());
    assert!(
        !h.app().open.as_ref().unwrap().project.is_dirty(),
        "reload clears the unsaved graphics edit and metadata marks"
    );
    let document = &h.app().documents[doc_index(&h, &paint_key)];
    assert!(!document.dirty);
    assert!(
        !document.undo.can_undo(),
        "reload clears the graphics document undo stack"
    );
    assert_eq!(h.ui()[dock].is_panel_dirty(&panel_id), Some(false));
    // The shared bitmap cache now decodes the disk PNG.
    let source = h.app().bitmaps.as_ref().expect("bitmap source");
    let cached = source
        .pixels(eostudio_render::BitmapRef::new(24, 101))
        .expect("cached bitmap");
    assert_eq!(&cached.pixels[..4], &[10, 200, 30, 255]);
    // The paint document's own layer image was rebuilt from disk too.
    let paint = h.app().documents[doc_index(&h, &paint_key)]
        .paint
        .as_ref()
        .expect("paint doc");
    let base = paint.layers.first().expect("base layer");
    assert_eq!(&base.image.pixels[..4], &[10, 200, 30, 255]);
}

fn original_format(h: &Harness<App>) -> eostudio_egf::bitmap::BitmapFormat {
    h.app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_format("gfx024", 101)
        .cloned()
        .expect("format")
}

#[test]
fn conflicted_lock_is_repaired_on_open_and_reload_and_reported() {
    let temp = TempDir::new("m10-c-lock");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    write_small_project(&project_dir, &[("sword", "Sword"), ("shield", "Shield")]);
    let first_conflict = "\
<<<<<<< HEAD
[items]
sword = 1
shield = 2
_high_water = 2
=======
[items]
sword = 1
blade = 2
_high_water = 2
>>>>>>> feature
";
    fs::write(project_dir.join("ids.lock.toml"), first_conflict).expect("write conflicted lock");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let open = h.app().open.as_ref().expect("open project");
    let lock = &open.project.lock;
    let items = lock.table("items").expect("items lock");
    assert_eq!(items.id_of(&key("sword")), Some(1));
    assert_eq!(items.id_of(&key("shield")), Some(2), "base side keeps id 2");
    assert_eq!(
        items.id_of(&key("blade")),
        Some(3),
        "other key gets fresh id 3"
    );
    assert_eq!(items.high_water(), 3);
    assert!(open.project.is_dirty(), "repaired lock is marked dirty");
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Repaired conflicted ids.lock.toml")),
        "repair is reported in Output: {:?}",
        h.app().output_lines
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("blade") && line.contains('3')),
        "merge choice is reported in Output: {:?}",
        h.app().output_lines
    );
    let ok = h
        .find::<Button<Msg>>("OK")
        .expect("lock repair prompt is shown");
    h.click_widget(ok);
    let _ = h.render();

    // A conflicted lock appearing while the project is open is repaired on reload too.
    let second_conflict = "\
<<<<<<< HEAD
[items]
sword = 1
shield = 2
_high_water = 2
=======
[items]
sword = 1
relic = 2
_high_water = 2
>>>>>>> feature
";
    fs::write(project_dir.join("ids.lock.toml"), second_conflict).expect("write conflict");

    // The repaired lock is dirty, so the second external conflict asks first.
    let _ = wait_for_conflict(&mut h, "ids.lock.toml");
    let use_disk = wait_dialog_button(&mut h, "Use Disk");
    h.click_widget(use_disk);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.lock.table("items"))
                .and_then(|items| items.id_of(&key("relic")))
                == Some(3)
        }),
        "reload repairs a conflicted lock"
    );
    let open = h.app().open.as_ref().expect("open project");
    let items = open.project.lock.table("items").expect("items lock");
    assert_eq!(items.id_of(&key("shield")), Some(2));
    assert_eq!(items.id_of(&key("relic")), Some(3));
    assert_eq!(items.high_water(), 3);
    assert!(open.project.is_dirty());
    assert_eq!(
        h.app()
            .output_lines
            .iter()
            .filter(|line| line.contains("Repaired conflicted ids.lock.toml"))
            .count(),
        2,
        "both repairs are reported in Output"
    );
    let ok = h
        .find::<Button<Msg>>("OK")
        .expect("reload lock repair prompt is shown");
    h.click_widget(ok);
    let _ = h.render();
}

#[test]
fn changed_on_disk_dialog_lists_all_conflicts_and_use_all_disk() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture(
        "r2-files-all-conflicts",
        &[("sword", "Sword"), ("shield", "Shield")],
    ) else {
        return;
    };
    let sword = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &sword, "Mine Sword");
    let shield = open_record(&mut h, "shield");
    make_studio_edit(&mut h, &shield, "Mine Shield");
    let sword_path = project_path(&h, "items/sword.toml");
    let shield_path = project_path(&h, "items/shield.toml");
    replace_record_name(&sword_path, "Sword", "Disk Sword");
    replace_record_name(&shield_path, "Shield", "Disk Shield");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.changed_on_disk_dialog.as_ref().is_some_and(|dialog| {
                dialog
                    .items
                    .iter()
                    .any(|item| item.path == "items/sword.toml")
                    && dialog
                        .items
                        .iter()
                        .any(|item| item.path == "items/shield.toml")
            })
        }),
        "both conflicts are listed in one dialog"
    );
    let displays: Vec<String> = h
        .app()
        .changed_on_disk_dialog
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|item| item.display.clone())
        .collect();
    assert!(displays.contains(&"Mine Sword".to_owned()), "{displays:?}");
    assert!(displays.contains(&"Mine Shield".to_owned()), "{displays:?}");
    assert_eq!(
        item_name(&h, "sword").as_deref(),
        Some("Mine Sword"),
        "neither conflict reloaded silently"
    );
    assert_eq!(item_name(&h, "shield").as_deref(), Some("Mine Shield"));
    let use_all = wait_dialog_button(&mut h, "Use Disk for All");
    h.click_widget(use_all);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            let sword_ok = app
                .open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Disk Sword".to_owned()));
            let shield_ok = app
                .open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("shield")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Disk Shield".to_owned()));
            sword_ok && shield_ok && app.changed_on_disk_dialog.is_none()
        }),
        "Use All Disk reloads every listed item"
    );
    assert!(!h.app().documents.iter().any(|document| document.dirty));
}

#[test]
fn changed_on_disk_dialog_keyboard_and_screenshots_both_sizes() {
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let Some((mut h, _temp, _hooks)) = open_watch_fixture_at(
            &format!("r2-files-dialog-{label}"),
            &[("sword", "Sword")],
            width,
            height,
        ) else {
            return;
        };
        let _doc = open_record(&mut h, "sword");
        // Open a dirty document and make an external change.
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: key("sword"),
        };
        make_studio_edit(&mut h, &doc, "Studio Sword");
        let path = project_path(&h, "items/sword.toml");
        replace_record_name(&path, "Sword", "Disk Sword");
        let _ = wait_for_conflict(&mut h, "items/sword.toml");
        let _ = h.render();
        let cancel = changed_on_disk_cancel(&mut h);
        let dialog = h.app().changed_on_disk_dialog.as_ref().unwrap();
        let form = dialog.form;
        let cancel_rect = h.widget_rect(cancel).expect("Cancel is laid out");
        let client = h.form_client_rect(form).expect("dialog client rect");
        assert!(
            cancel_rect.y + cancel_rect.height <= client.y + client.height
                && cancel_rect.x + cancel_rect.width <= client.x + client.width,
            "Cancel fits inside dialog client at {label}: {cancel_rect:?} in {client:?}"
        );
        let buttons = [
            (dialog.keep, "Keep Mine"),
            (dialog.use_disk, "Use Disk"),
            (dialog.show_diff, "Show Diff"),
            (dialog.keep_all, "Keep Mine for All"),
            (dialog.use_all, "Use Disk for All"),
            (cancel, "Cancel"),
        ];
        let mut accelerators = std::collections::BTreeSet::new();
        for (handle, expected) in buttons {
            let caption = h.ui()[handle].caption().to_owned();
            assert!(
                caption.replace('&', "") == expected,
                "button caption {caption:?} reads {expected:?}"
            );
            let accel = caption
                .chars()
                .skip_while(|ch| *ch != '&')
                .nth(1)
                .unwrap_or_else(|| panic!("{expected} has an accelerator: {caption:?}"));
            assert!(
                accelerators.insert(accel.to_ascii_lowercase()),
                "accelerators are distinct: {caption:?}"
            );
        }
        save_app_screenshot(&mut h, &format!("r2-files-changed-on-disk-{label}.png"));

        // Keyboard alone: Tab from the item list reaches the item actions; Space
        // activates Show Diff and Enter activates Keep Mine.
        let list = h.app().changed_on_disk_dialog.as_ref().unwrap().list;
        h.focus_widget(list);
        let mut reached_show_diff = false;
        for _ in 0..8 {
            h.press_key(InputKey::Tab, Modifiers::NONE);
            let _ = h.render();
            let show = h
                .app()
                .changed_on_disk_dialog
                .as_ref()
                .map(|dialog| dialog.show_diff);
            if show.is_some_and(|handle| h.has_focus(handle)) {
                reached_show_diff = true;
                break;
            }
        }
        assert!(reached_show_diff, "Tab reaches Show Diff by keyboard");
        h.press_key(InputKey::Space, Modifiers::NONE);
        let _ = h.render();
        assert!(
            h.app()
                .changed_on_disk_dialog
                .as_ref()
                .is_some_and(|dialog| dialog.showing_diff),
            "Space activates Show Diff"
        );
        save_app_screenshot(
            &mut h,
            &format!("r2-files-changed-on-disk-diff-{label}.png"),
        );
        let mut reached_keep = false;
        for _ in 0..10 {
            h.press_key(InputKey::Tab, Modifiers::NONE);
            let _ = h.render();
            let keep = h
                .app()
                .changed_on_disk_dialog
                .as_ref()
                .map(|dialog| dialog.keep);
            if keep.is_some_and(|handle| h.has_focus(handle)) {
                reached_keep = true;
                break;
            }
        }
        assert!(reached_keep, "Tab reaches Keep Mine by keyboard");
        h.press_key(InputKey::Enter, Modifiers::NONE);
        let _ = h.render();
        assert!(
            h.app().changed_on_disk_dialog.is_none(),
            "Enter activates Keep Mine"
        );
        assert_eq!(item_name(&h, "sword").as_deref(), Some("Studio Sword"));
    }
}

#[test]
fn keep_mine_records_accepted_disk_version_and_save_rechecks_after_changes() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-files-keep-baseline", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Mine Sword");
    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk One");
    let _ = wait_for_conflict(&mut h, "items/sword.toml");
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(h.app().changed_on_disk_dialog.is_none());
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Mine Sword"));

    // The next Ctrl+S does not ask again for the version already kept.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(
        h.app().changed_on_disk_dialog.is_none(),
        "Keep Mine accepted that disk version and Ctrl+S saves it"
    );
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Mine Sword")
    );
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());

    // Save mode: if the file changes again while the dialog is open, Keep
    // Mine goes through the checked save and asks about the newer version.
    make_studio_edit(&mut h, &doc, "Mine Two");
    replace_record_name(&path, "Mine Sword", "Disk Two");
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(h.app().changed_on_disk_dialog.is_some());
    replace_record_name(&path, "Disk Two", "Disk Three");
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(
        h.app().changed_on_disk_dialog.is_some(),
        "a disk change while the dialog was open is caught again"
    );
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Disk Three"),
        "nothing was overwritten before the newer version was decided"
    );
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(h.app().changed_on_disk_dialog.is_none());
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Mine Two")
    );
}

#[test]
fn save_continuation_closes_tab_project_and_switches_after_resolving_conflict() {
    crate::watch::set_watching_off_for_test(true);
    // Close tab after Save -> Keep Mine.
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-files-continue-tab", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Mine Sword");
    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");
    h.send(Msg::Menu(MenuMsg::CloseDocument));
    let _ = h.render();
    let save = wait_dialog_button(&mut h, "Save");
    h.click_widget(save);
    let _ = h.render();
    assert!(h.app().changed_on_disk_dialog.is_some());
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "the tab closes after the save resolves"
    );
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Mine Sword")
    );

    // Cancel during Close Project leaves the project open and nothing saved.
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Mine Again");
    replace_record_name(&path, "Mine Sword", "Disk Again");
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let save = wait_dialog_button(&mut h, "Save");
    h.click_widget(save);
    let _ = h.render();
    let cancel = wait_dialog_button(&mut h, "Cancel");
    h.click_widget(cancel);
    let _ = h.render();
    assert!(h.app().open.is_some(), "Cancel keeps the project open");
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Mine Again"));
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Disk Again"),
        "nothing saved on Cancel"
    );

    // Close Project after Save -> Use Disk completes the close.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let save = wait_dialog_button(&mut h, "Save");
    h.click_widget(save);
    let _ = h.render();
    let use_disk = wait_dialog_button(&mut h, "Use Disk");
    h.click_widget(use_disk);
    let _ = h.render();
    assert!(
        h.app().open.is_none(),
        "the requested Close Project continues after the save/conflict finishes"
    );

    // Switch project after Save -> Keep Mine still opens the requested project.
    let Some((mut h, temp2, _hooks2)) =
        open_watch_fixture("r2-files-continue-switch", &[("sword", "Sword")])
    else {
        return;
    };
    let other = temp2.path.join("other_project");
    {
        let mut project = Project::from_preset("0.3.x", "Other Project").unwrap();
        project
            .save(&NativeFs, &other.to_string_lossy())
            .expect("save other");
    }
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Mine Switch");
    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Switch");
    h.send(Msg::Menu(MenuMsg::OpenRecent(other.clone())));
    let _ = h.render();
    let save = wait_dialog_button(&mut h, "Save");
    h.click_widget(save);
    let _ = h.render();
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open.as_ref().is_some_and(|open| open.path == other)
        }),
        "the requested project switch continues after the save resolves"
    );
}

#[test]
fn save_continuation_import_runs_after_conflict_resolution_and_cancel_drops_it() {
    let Some(server) = eostudio_testdata::server() else {
        return;
    };
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-files-continue-import", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Mine Sword");
    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");

    h.send(Msg::Menu(MenuMsg::ImportProject));
    let _ = h.render();
    h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![
        server.join("pub/dat001.eif"),
    ])));
    let _ = h.render();
    let row_index = h
        .app()
        .import_dialog
        .as_ref()
        .expect("Import dialog open")
        .rows
        .iter()
        .position(|row| row.info.label == "Items")
        .expect("Items row");
    h.send(Msg::Work(WorkMsg::ImportSelect(Some(row_index))));
    let _ = h.render();
    h.send(Msg::Work(WorkMsg::ImportExisting(true)));
    let _ = h.render();
    h.send(Msg::Work(WorkMsg::ImportStart));
    let _ = h.render();
    assert!(
        h.app().changed_on_disk_dialog.is_some(),
        "starting an import with a newer disk version asks first"
    );

    // Cancel at the disk conflict drops the pending import; nothing is saved
    // and the import dialog stays open without starting a job.
    let cancel = changed_on_disk_cancel(&mut h);
    h.click_widget(cancel);
    let _ = h.render();
    assert!(h.app().changed_on_disk_dialog.is_none());
    assert!(h.app().import_dialog.is_some());
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Mine Sword"));
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Disk Sword"),
        "Cancel saves nothing"
    );
    assert!(h.app().build_state.active_token.is_none());

    // Resolving the conflict lets the requested import continue.
    h.send(Msg::Work(WorkMsg::ImportStart));
    let _ = h.render();
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    assert!(
        wait_until(&mut h, Duration::from_secs(120), |app| {
            app.import_dialog.is_none()
                && app.build_state.active_token.is_none()
                && app
                    .open
                    .as_ref()
                    .and_then(|open| open.project.tables.get("items"))
                    .is_some_and(|items| items.len() >= 490)
        }),
        "the requested import continues after the conflict is resolved"
    );
}

#[test]
fn save_continuation_exit_is_dropped_on_cancel_and_exits_after_keep_mine() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-files-continue-exit", &[("sword", "Sword")])
    else {
        return;
    };
    let main_form = h.app().form;
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Mine Sword");
    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");

    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    let save = wait_dialog_button(&mut h, "Save");
    h.click_widget(save);
    let _ = h.render();
    let cancel = wait_dialog_button(&mut h, "Cancel");
    h.click_widget(cancel);
    let _ = h.render();
    assert!(h.app().open.is_some(), "Cancel keeps the app open");
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Mine Sword"));
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Disk Sword"),
        "Cancel saves nothing"
    );

    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    let save = wait_dialog_button(&mut h, "Save");
    h.click_widget(save);
    let _ = h.render();
    let keep = wait_dialog_button(&mut h, "Keep Mine");
    h.click_widget(keep);
    let _ = h.render();
    // The save runs in the background; the exit follows when it is done.
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.form_state(main_form).is_some() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    assert_eq!(
        h.form_state(main_form),
        None,
        "the requested exit continues after the save resolves"
    );
    assert!(
        fs::read_to_string(&path)
            .expect("disk record")
            .contains("Mine Sword"),
        "the save completed before exiting"
    );
}

#[test]
fn r5_background_save_is_ignored_by_watcher_before_save_finishes() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let Some((mut h, _temp, _hooks)) = open_watch_fixture(
        "r5-watch-background-save",
        &[("sword", "Sword"), ("shield", "Shield")],
    ) else {
        eprintln!("skipping r5_background_save_is_ignored_by_watcher_before_save_finishes");
        return;
    };
    let sword = open_record(&mut h, "sword");
    let shield = open_record(&mut h, "shield");
    make_studio_edit(&mut h, &sword, "Saved Sword");
    make_studio_edit(&mut h, &shield, "Saved Shield");
    let hold = Arc::new(AtomicBool::new(true));
    let hold_after = Arc::new(AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: Some(hold_after.clone()),
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    hold.store(false, Ordering::SeqCst);
    let sword_path = project_path(&h, "items/sword.toml");
    let shield_path = project_path(&h, "items/shield.toml");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let sword_text = fs::read_to_string(&sword_path).unwrap_or_default();
        let shield_text = fs::read_to_string(&shield_path).unwrap_or_default();
        if sword_text.contains("Saved Sword") && shield_text.contains("Saved Shield") {
            break;
        }
        assert!(Instant::now() < deadline, "worker did not write both files");
        std::thread::sleep(Duration::from_millis(10));
    }
    let root = h.app().open.as_ref().unwrap().path.clone();
    let root_text = root.to_string_lossy().into_owned();
    for path in ["items/sword.toml", "items/shield.toml"] {
        assert!(
            h.app()
                .open
                .as_ref()
                .unwrap()
                .project
                .matches_seen_content(&NativeFs, &root_text, path),
            "worker recorded the expected hash for {path} before replacing it"
        );
    }
    let before = h.app().watch.batch_count;
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.watch.batch_count > before
        }),
        "the watcher delivered the save's own batch"
    );
    assert!(
        h.app().changed_on_disk_dialog.is_none(),
        "the studio's own background save does not look like an external change"
    );
    assert!(
        h.app().open.as_ref().unwrap().project.is_dirty(),
        "the save is still running while its completion is held"
    );
    hold_after.store(false, Ordering::SeqCst);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open
                .as_ref()
                .is_some_and(|open| !open.project.is_dirty())
        }),
        "the held save finishes cleanly"
    );
}

#[test]
#[ignore = "perf: run on the Windows host with --ignored"]
fn r2_files_perf_external_reload_one_record_and_thousand_pngs() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2_files_perf_external_reload: server data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r2_files_perf_external_reload: client data is missing");
        return;
    };
    let temp = TempDir::new("r2-files-perf-reload");
    let project_dir = temp.path.join("project");
    import_test_project_with_client(&server, &client, &project_dir);
    let root = project_dir.to_string_lossy().into_owned();
    let mut loaded = Project::load(&NativeFs, &root).expect("load project");
    let (table, key, _) = first_record_with_name(&loaded);
    let record_relative = format!("{table}/{key}.toml");
    let record_path = project_dir.join(&record_relative);
    let old_text = fs::read_to_string(&record_path).expect("record");
    let edited = old_text.replace("\"Sword\"", "\"Perf Sword\"");
    let edited = if edited != old_text {
        edited
    } else {
        old_text.replacen("name = \"", "name = \"Perf ", 1)
    };
    unshare_file(&record_path);
    fs::write(&record_path, edited).expect("write changed record");
    let started = Instant::now();
    let report = loaded.reload_changed(&NativeFs, &root, &[record_relative]);
    let record_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert!(!report.changes.is_empty());
    eprintln!("perf external one-record reload: {record_ms:.3} ms");
    perf_budget("external one-record reload", record_ms, 16.0, true);

    // Prepare 1,000 changed PNG files in one library (a real library if big
    // enough, otherwise the library with most resources plus new ids).
    let library = loaded
        .gfx_file_names()
        .into_iter()
        .max_by_key(|file| loaded.gfx_ids(file).len())
        .expect("a graphics library")
        .to_owned();
    let existing = loaded.gfx_ids(&library);
    let base_id = existing.iter().copied().max().unwrap_or(0) + 1;
    let template_id = existing.first().copied().unwrap_or(1);
    let template_png = loaded
        .gfx_png_bytes(&NativeFs, &root, &library, template_id)
        .expect("template PNG");
    let gfx_dir = project_dir.join("gfx").join(&library);
    fs::create_dir_all(&gfx_dir).expect("gfx dir");
    let mut paths = Vec::with_capacity(1000);
    for offset in 0..1000u32 {
        let id = base_id + offset;
        fs::write(gfx_dir.join(format!("{id}.png")), &template_png).expect("write png");
        paths.push(format!("gfx/{library}/{id}.png"));
    }
    let started = Instant::now();
    let report = loaded.reload_changed(&NativeFs, &root, &paths);
    let png_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(report.changes.len(), 1000);
    eprintln!("perf 1,000 external PNG reload in one library: {png_ms:.3} ms");
    perf_budget(
        "1,000 external PNGs reload in one library",
        png_ms,
        1000.0,
        true,
    );
}

#[test]
fn watcher_ignores_temporary_save_files() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-watch-temp-ignore", &[("sword", "Sword")])
    else {
        return;
    };
    let before = h.app().watch.batch_count;
    let root = h.app().open.as_ref().unwrap().path.clone();
    fs::write(root.join(".eostudio-tmp-123-0"), b"partial").expect("temp file");
    fs::create_dir_all(root.join("items")).expect("items dir");
    fs::write(root.join("items/.eostudio-tmp-9-1"), b"partial").expect("nested temp file");
    let _ = h.wait_for_message(Duration::from_millis(700));
    assert_eq!(
        h.app().watch.batch_count,
        before,
        "temporary save files are ignored by the watcher"
    );
}

fn set_old_write_time(path: &Path) {
    use std::time::{Duration, SystemTime};
    let file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .expect("open file to set old write time");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(946_684_800);
    file.set_modified(old).expect("set old write time");
}

fn open_watch_gfx_fixture(label: &str) -> Option<(Harness<App>, TempDir, TestHooks, Vec<u8>)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let image = eostudio_egf::bitmap::Rgba8Image::new(2, 2, [255, 0, 0, 255].repeat(4))
        .expect("test image");
    let png = eostudio_egf::png::encode_png(&image).expect("encode PNG");
    let mut project = Project::from_preset("0.3.x", "Watch Gfx Project").expect("preset");
    project.gfx_insert_png(
        "gfx003",
        7,
        png.clone(),
        eostudio_egf::bitmap::BitmapFormat::default_new(),
    );
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, 1100, 720);
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    Some((h, temp, hooks, png))
}

#[test]
fn external_change_with_old_write_time_is_noticed_in_place_and_rename() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-watch-old-time", &[("sword", "Sword")])
    else {
        return;
    };
    let path = project_path(&h, "items/sword.toml");

    // In-place write with an old write time.
    replace_record_name(&path, "Sword", "First Disk");
    set_old_write_time(&path);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("First Disk".to_owned()))
        }),
        "in-place replacement with an old write time is reloaded"
    );

    // Rename a replacement with an old write time over the file.
    let replacement = path.with_extension("toml.new");
    let text = fs::read_to_string(&path).expect("read edited record");
    fs::write(&replacement, text.replace("First Disk", "Renamed Disk")).expect("write replacement");
    set_old_write_time(&replacement);
    fs::rename(&replacement, &path).expect("rename replacement over target");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|records| records.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Renamed Disk".to_owned()))
        }),
        "rename replacement with an old write time is reloaded"
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.starts_with("Reloaded ")),
        "the real external changes are reported"
    );
}

#[test]
fn read_and_time_only_change_do_not_report_reload() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-watch-time-only", &[("sword", "Sword")])
    else {
        return;
    };
    let path = project_path(&h, "items/sword.toml");
    let before_batch = h.app().watch.batch_count;
    let before_reload = h.app().watch.reload_count;
    let before_logs = h.app().output_lines.len();

    let _ = fs::read(&path).expect("read record file");
    set_old_write_time(&path);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.watch.batch_count > before_batch
        }),
        "the read/time event batch was delivered"
    );
    assert_eq!(
        h.app().watch.reload_count,
        before_reload,
        "unchanged disk bytes do not reload"
    );
    assert!(
        h.app().output_lines[before_logs..]
            .iter()
            .all(|line| !line.starts_with("Reloaded ")),
        "no external-reload message when nothing changed: {:?}",
        &h.app().output_lines[before_logs..]
    );
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Sword"));
}

#[test]
fn graphics_read_and_time_only_change_are_ignored_but_replace_is_noticed() {
    let Some((mut h, _temp, _hooks, original_png)) = open_watch_gfx_fixture("r2-watch-gfx-time")
    else {
        return;
    };
    let root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let loaded = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_png_bytes(&NativeFs, &root, "gfx003", 7)
        .expect("load PNG baseline");
    assert_eq!(loaded, original_png);
    let path = project_path(&h, "gfx/gfx003/7.png");
    let before_batch = h.app().watch.batch_count;
    let before_reload = h.app().watch.reload_count;
    let before_logs = h.app().output_lines.len();

    let _ = fs::read(&path).expect("read PNG");
    set_old_write_time(&path);
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.watch.batch_count > before_batch
        }),
        "the graphics read/time event batch was delivered"
    );
    assert_eq!(
        h.app().watch.reload_count,
        before_reload,
        "a read/time-only event on unchanged graphics bytes does not reload"
    );
    assert!(
        h.app().output_lines[before_logs..]
            .iter()
            .all(|line| !line.starts_with("Reloaded ")),
        "no external-reload message for unchanged graphics: {:?}",
        &h.app().output_lines[before_logs..]
    );

    let image =
        eostudio_egf::bitmap::Rgba8Image::new(2, 2, [0, 255, 0, 255].repeat(4)).expect("new image");
    let new_png = eostudio_egf::png::encode_png(&image).expect("encode new PNG");
    let replacement = path.with_extension("png.new");
    fs::write(&replacement, &new_png).expect("write replacement PNG");
    set_old_write_time(&replacement);
    fs::rename(&replacement, &path).expect("rename replacement PNG over target");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.watch.reload_count > before_reload
        }),
        "replaced graphics bytes with an old write time are noticed"
    );
    assert!(
        h.app().output_lines[before_logs..]
            .iter()
            .any(|line| line.starts_with("Reloaded ")),
        "the graphics replacement is reported"
    );
}

#[test]
fn seen_content_broken_file_restored_to_original_reloads() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-fix2-seen-broken", &[("sword", "Sword")])
    else {
        return;
    };
    let path = project_path(&h, "items/sword.toml");
    let original = fs::read(&path).expect("original record bytes");
    fs::write(&path, b"name = [broken on disk").expect("break record");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open
                .as_ref()
                .is_some_and(|open| open.project.broken_files.contains_key("items/sword.toml"))
        }),
        "the broken file is recorded after the failed reload"
    );
    fs::write(&path, &original).expect("restore original bytes");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open.as_ref().is_some_and(|open| {
                !open.project.broken_files.contains_key("items/sword.toml")
                    && open
                        .project
                        .tables
                        .get("items")
                        .and_then(|items| items.get(&key("sword")))
                        .and_then(|record| record.get("name"))
                        == Some(&Value::Str("Sword".to_owned()))
            })
        }),
        "restoring bytes older than the failed parse reloads the file"
    );
}

#[test]
fn seen_content_graphics_delete_then_restore_same_bytes_reloads() {
    let Some((mut h, _temp, _hooks, original_png)) =
        open_watch_gfx_fixture("r2-fix2-seen-gfx-delete")
    else {
        return;
    };
    let root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let _ = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_png_bytes(&NativeFs, &root, "gfx003", 7)
        .expect("read PNG");
    let path = project_path(&h, "gfx/gfx003/7.png");
    fs::remove_file(&path).expect("delete PNG");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open.as_ref().is_some_and(|open| {
                open.project
                    .graphics
                    .files
                    .get("gfx003")
                    .and_then(|gfx| gfx.bitmaps.get(&7))
                    .is_none()
            })
        }),
        "the deleted PNG is removed from the project graphics"
    );
    fs::write(&path, &original_png).expect("restore PNG bytes");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open.as_ref().is_some_and(|open| {
                open.project
                    .graphics
                    .files
                    .get("gfx003")
                    .is_some_and(|gfx| gfx.bitmaps.contains_key(&7))
            })
        }),
        "restoring the same PNG bytes after deletion reloads the bitmap"
    );
}

#[test]
fn seen_content_save_s2_then_back_to_s1_reloads_s1() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-fix2-seen-save-s1", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Saved One");
    let before_batch = h.app().watch.batch_count;
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let path = project_path(&h, "items/sword.toml");
    let s1 = fs::read(&path).expect("saved S1 bytes");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.watch.batch_count > before_batch
        }),
        "the save's own event batch is handled"
    );
    replace_record_name(&path, "Saved One", "Other Two");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|items| items.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Other Two".to_owned()))
        }),
        "external S2 reloads"
    );
    fs::write(&path, &s1).expect("restore S1 bytes");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|items| items.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Saved One".to_owned()))
        }),
        "returning to the last saved S1 content is a real change from S2"
    );
}

#[test]
fn seen_content_saved_file_delete_then_restore_same_bytes_reloads() {
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture("r2-fix2-seen-save-delete", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Saved Sword");
    let before_batch = h.app().watch.batch_count;
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let path = project_path(&h, "items/sword.toml");
    let saved = fs::read(&path).expect("saved bytes");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.watch.batch_count > before_batch
        }),
        "the save's own event batch is handled"
    );
    fs::remove_file(&path).expect("delete saved file");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open.as_ref().is_some_and(|open| {
                !open
                    .project
                    .tables
                    .get("items")
                    .is_some_and(|items| items.contains_key(&key("sword")))
            })
        }),
        "the deleted file removes the record"
    );
    fs::write(&path, &saved).expect("restore saved bytes");
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.open
                .as_ref()
                .and_then(|open| open.project.tables.get("items"))
                .and_then(|items| items.get(&key("sword")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Saved Sword".to_owned()))
        }),
        "restoring the same saved bytes after deletion reloads the record"
    );
}

#[test]
fn reading_changed_png_before_the_batch_does_not_hide_the_change() {
    let Some((mut h, _temp, _hooks, original_png)) =
        open_watch_gfx_fixture("r2-fix2-read-after-change")
    else {
        return;
    };
    let root = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .to_string_lossy()
        .into_owned();
    let read_before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_png_bytes(&NativeFs, &root, "gfx003", 7)
        .expect("initial read");
    assert_eq!(read_before, original_png);
    let path = project_path(&h, "gfx/gfx003/7.png");
    let image =
        eostudio_egf::bitmap::Rgba8Image::new(2, 2, [0, 255, 0, 255].repeat(4)).expect("new image");
    let new_png = eostudio_egf::png::encode_png(&image).expect("encode new PNG");
    let before_batch = h.app().watch.batch_count;
    let before_reload = h.app().watch.reload_count;
    fs::write(&path, &new_png).expect("external PNG change");

    // Read the changed bytes before the watcher's debounce batch arrives.
    let read_between = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_png_bytes(&NativeFs, &root, "gfx003", 7)
        .expect("read changed bytes before batch");
    assert_eq!(read_between, new_png);
    assert!(
        wait_until(&mut h, Duration::from_secs(5), |app| {
            app.watch.batch_count > before_batch
        }),
        "the changed PNG event batch is delivered"
    );
    assert!(
        h.app().watch.reload_count > before_reload,
        "reading changed PNG bytes before the batch must not hide the external change"
    );
}

fn open_watch_fixture_with_client_file(label: &str) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    write_small_project(&project_dir, &[("sword", "Sword")]);
    {
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::load(&NativeFs, &root).expect("load project");
        project.insert_client_file("help/index.txt".to_owned(), b"hello\n".to_vec());
        project.save(&NativeFs, &root).expect("save client file");
    }
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, 1100, 720);
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let _ = h.render();
    Some((h, temp, hooks))
}

#[test]
fn folder_event_for_existing_client_folder_is_skipped_before_content_check() {
    crate::watch::set_watching_off_for_test(true);
    let Some((mut h, _temp, _hooks)) = open_watch_fixture_with_client_file("r2-watch-folder")
    else {
        return;
    };
    let output_before = h.app().output_lines.clone();
    let reload_before = h.app().watch.reload_count;
    let status = h.app().status;
    let status_before = h.ui()[status].text(0).unwrap_or("").to_owned();
    // Windows reports the parent folder as changed whenever a file inside is written.
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["client/help".to_owned()],
    }));
    let _ = h.render();
    assert_eq!(
        h.app().output_lines,
        output_before,
        "a folder event logs no error or reload line"
    );
    assert_eq!(
        h.ui()[status].text(0).unwrap_or(""),
        status_before,
        "a folder event shows no status message"
    );
    assert_eq!(h.app().watch.reload_count, reload_before);
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.client_files.contains_key("help/index.txt")),
        "the project still knows its client file"
    );
}

#[test]
fn removed_client_folder_is_noticed_and_removes_the_files_under_it() {
    crate::watch::set_watching_off_for_test(true);
    let Some((mut h, _temp, _hooks)) =
        open_watch_fixture_with_client_file("r2-watch-folder-removed")
    else {
        return;
    };
    let folder = project_path(&h, "client/help");
    fs::remove_dir_all(&folder).expect("remove client/help outside the app");
    let reload_before = h.app().watch.reload_count;
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["client/help".to_owned()],
    }));
    let _ = h.render();
    assert!(
        h.app().watch.reload_count > reload_before,
        "removing the folder is a real reload"
    );
    let project = &h.app().open.as_ref().expect("open").project;
    assert!(
        !project.client_files.contains_key("help/index.txt"),
        "the file under the removed folder is gone from the project"
    );
    let status = h.app().status;
    let status_text = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        status_text.contains("Reloaded"),
        "the status bar reports the reload: {status_text:?}"
    );
}

#[test]
fn folder_with_three_records_renamed_inside_project_reloads() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture_prepared(
        "r3-watch-folder-rename",
        &[("alpha", "Alpha"), ("beta", "Beta"), ("gamma", "Gamma")],
        1100,
        720,
        |project_dir| {
            fs::rename(project_dir.join("items"), project_dir.join("staging"))
                .expect("move items folder aside before opening");
        },
    ) else {
        return;
    };
    assert!(h.app().watch.is_watching(), "the real watcher is running");
    assert_eq!(
        item_name(&h, "alpha"),
        None,
        "project opened without the folder"
    );
    let staging = project_path(&h, "staging");
    let items = project_path(&h, "items");
    fs::rename(&staging, &items).expect("rename the folder inside the project");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            ["alpha", "beta", "gamma"].iter().all(|item| {
                app.open
                    .as_ref()
                    .and_then(|open| open.project.tables.get("items"))
                    .and_then(|records| records.get(&key(item)))
                    .is_some()
            })
        }),
        "the three records inside the renamed folder reload without a restart"
    );
    assert_eq!(item_name(&h, "alpha").as_deref(), Some("Alpha"));
    assert_eq!(item_name(&h, "beta").as_deref(), Some("Beta"));
    assert_eq!(item_name(&h, "gamma").as_deref(), Some("Gamma"));
}

#[test]
fn folder_with_three_records_moved_in_from_outside_reloads() {
    let Some((mut h, temp, _hooks)) = open_watch_fixture_prepared(
        "r3-watch-folder-moved-in",
        &[("alpha", "Alpha"), ("beta", "Beta"), ("gamma", "Gamma")],
        1100,
        720,
        |project_dir| {
            let outside = project_dir
                .parent()
                .expect("temp dir")
                .join("outside-items");
            fs::rename(project_dir.join("items"), &outside)
                .expect("move items folder outside before opening");
        },
    ) else {
        return;
    };
    assert!(h.app().watch.is_watching(), "the real watcher is running");
    assert_eq!(
        item_name(&h, "alpha"),
        None,
        "project opened without the folder"
    );
    let outside = temp.path.join("outside-items");
    let items = project_path(&h, "items");
    fs::rename(&outside, &items).expect("move the folder in from outside");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            ["alpha", "beta", "gamma"].iter().all(|item| {
                app.open
                    .as_ref()
                    .and_then(|open| open.project.tables.get("items"))
                    .and_then(|records| records.get(&key(item)))
                    .is_some()
            })
        }),
        "the three records inside the moved-in folder reload without a restart"
    );
    assert_eq!(item_name(&h, "alpha").as_deref(), Some("Alpha"));
    assert_eq!(item_name(&h, "beta").as_deref(), Some("Beta"));
    assert_eq!(item_name(&h, "gamma").as_deref(), Some("Gamma"));
}

#[test]
fn external_bitmap_replacement_drops_stale_paint_layers_with_a_message() {
    use crate::msg::{PaintLayerAction, PaintMsg};
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project_full("r3-paint-watch-layers")
    else {
        return;
    };
    let key = DocKey::GfxPaint {
        file: "gfx021".to_owned(),
        id: 7,
    };
    h.send(Msg::Document(DocumentMsg::Open(key.clone())));
    let _ = h.render();
    let _ = h.render();
    let (frame_resource, frame_slice, frame_rect) = {
        let index = doc_index(&h, &key);
        let frame = &h.app().documents[index]
            .paint
            .as_ref()
            .expect("paint")
            .frames[0];
        (frame.resource, frame.slice, frame.rect)
    };
    let layer_key =
        eostudio_core::gfx_layers::GfxLayerKey::new("gfx021", 7, frame_resource, frame_slice);
    h.send(Msg::Paint(PaintMsg::LayerAction {
        doc: key.clone(),
        action: PaintLayerAction::Add,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let toml_rel = eostudio_core::gfx_layers::layer_toml_path(&layer_key);
    let png_rel = eostudio_core::gfx_layers::layer_png_path(&layer_key, 1);
    let root = h.app().open.as_ref().expect("open").path.to_path_buf();
    assert!(root.join(&toml_rel).exists());
    assert!(root.join(&png_rel).exists());

    // Another program replaces the flattened frame bitmap.
    let original = {
        let open = h.app().open.as_ref().expect("open");
        let root = open.path.to_string_lossy().into_owned();
        open.project
            .gfx_load_image(&NativeFs, &root, "gfx021", frame_resource)
            .expect("bitmap")
    };
    let replacement = eostudio_egf::bitmap::Rgba8Image::new(
        original.width,
        original.height,
        [20, 30, 40, 255].repeat((original.width * original.height) as usize),
    )
    .expect("replacement");
    fs::write(
        root.join(format!("gfx/gfx021/{frame_resource}.png")),
        eostudio_egf::png::encode_png(&replacement).expect("png"),
    )
    .expect("write external bitmap");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            let project_layers_gone = app
                .open
                .as_ref()
                .is_some_and(|open| open.project.gfx_frame_layers(&layer_key).is_none());
            let document_reloaded = app
                .documents
                .iter()
                .find(|document| document.key == key)
                .and_then(|document| document.paint.as_ref())
                .is_some_and(|paint| paint.layers.len() == 1);
            project_layers_gone && document_reloaded
        }),
        "stale layers were not dropped after the external bitmap replacement"
    );
    let expected = {
        let open = h.app().open.as_ref().expect("open");
        let subject = crate::display::gfx_subject_title(Some(&open.project), "gfx021", 7);
        format!(
            "The picture of {subject} was changed outside Paint, so its saved layers no longer fit. They will be removed when you save."
        )
    };
    let matching: Vec<&String> = h
        .app()
        .output_lines
        .iter()
        .filter(|line| line.contains("picture of"))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "one plain Output entry for the frame group: {:?}",
        h.app().output_lines
    );
    assert_eq!(
        matching[0], &expected,
        "plain stale-layer message in Output"
    );
    assert!(
        !matching[0].contains("gfx021") && !matching[0].to_ascii_lowercase().contains("stale"),
        "Output has no raw id or jargon: {matching:?}"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(!root.join(&toml_rel).exists());
    assert!(!root.join(&png_rel).exists());
    let root_text = root.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root_text).expect("reloaded project");
    assert_eq!(
        loaded
            .gfx_load_image(&NativeFs, &root_text, "gfx021", frame_resource)
            .expect("flattened wins")
            .pixels[((frame_rect.y * replacement.width + frame_rect.x) * 4) as usize..][..4],
        [20, 30, 40, 255]
    );
}
