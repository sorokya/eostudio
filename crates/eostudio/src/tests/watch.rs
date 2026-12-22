use super::harness::*;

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
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    write_small_project(&project_dir, items);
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
        h.app().watch.pending.is_empty() && h.app().watch.notices.is_empty(),
        "no notice for a clean document"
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
    assert!(h.app().watch.notices.is_empty());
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
    assert!(h.app().watch.notices.is_empty());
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
                let (showing_diff, diff_handle) = {
                    let dialog = h
                        .app()
                        .changed_on_disk_dialog
                        .as_ref()
                        .expect("dialog stays open after Show Diff");
                    (dialog.showing_diff, dialog.diff)
                };
                assert!(showing_diff);
                let text = h.ui()[diff_handle].text().to_owned();
                assert!(
                    text.contains("Disk Sword") && text.contains("Mine Sword"),
                    "diff shows both versions: {text}"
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
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-files-png-reload") else {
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
    let base = paint
        .layers
        .iter()
        .find(|layer| layer.resource == 101)
        .expect("base layer");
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
    let use_all = wait_dialog_button(&mut h, "Use All Disk");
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
