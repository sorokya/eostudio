use super::harness::*;

use crate::msg::WatchMsg;
use eostudio_core::project::{QuestDialect, QuestSource, blank_record};

fn notice_text(h: &Harness<App>, doc: &DocKey) -> String {
    let project = h.app().open.as_ref().map(|open| open.project.as_ref());
    format!(
        "{} changed on disk while you have unsaved edits.",
        document_title(project, doc)
    )
}

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn write_small_project(dir: &Path, items: &[(&str, &str)]) {
    let mut project =
        Project::from_preset("0.3.x", "Watch Test Project", "0.3.x").expect("create preset");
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
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    write_small_project(&project_dir, items);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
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
fn dirty_document_shows_notice_and_reload_and_keep_mine_work() {
    let Some((mut h, _temp, _hooks)) = open_watch_fixture("m10-c-notice", &[("sword", "Sword")])
    else {
        return;
    };
    let doc = open_record(&mut h, "sword");
    make_studio_edit(&mut h, &doc, "Studio Sword");

    let path = project_path(&h, "items/sword.toml");
    replace_record_name(&path, "Sword", "Disk Sword");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.watch
                .pending
                .get(&doc)
                .is_some_and(|paths| paths.iter().any(|path| path == "items/sword.toml"))
        }),
        "dirty document holds the external change"
    );
    assert_eq!(
        item_name(&h, "sword").as_deref(),
        Some("Studio Sword"),
        "external change does not silently overwrite studio edits"
    );
    let bar = h
        .app()
        .watch
        .notices
        .get(&doc)
        .copied()
        .expect("notice bar created");
    let _ = h.render();
    assert!(h.ui()[bar.panel].is_visible(), "notice bar is visible");
    let expected_notice = notice_text(&h, &doc);
    assert_eq!(h.ui()[bar.label].caption(), expected_notice);
    assert!(
        !h.ui()[bar.label].caption().contains("Reload / Keep mine"),
        "notice text is informative without repeating button labels"
    );
    save_app_screenshot(&mut h, "m10-c-notice.png");

    // Keep mine keeps the studio edit, leaves the document dirty and hides the notice.
    h.click_widget(bar.keep);
    assert!(!h.ui()[bar.panel].is_visible(), "Keep mine hides the bar");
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

    // Another external change shows the notice again; Reload replaces the studio edit.
    replace_record_name(&path, "Disk Sword", "Disk Reloaded");
    assert!(
        wait_until(&mut h, Duration::from_secs(10), |app| {
            app.watch.pending.contains_key(&doc)
        }),
        "second external change notices again"
    );
    let bar = h
        .app()
        .watch
        .notices
        .get(&doc)
        .copied()
        .expect("notice bar reused");
    let _ = h.render();
    assert!(h.ui()[bar.panel].is_visible());
    h.click_widget(bar.reload);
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
        "Reload applies the external version and clears dirty edits"
    );
    assert_eq!(item_name(&h, "sword").as_deref(), Some("Disk Reloaded"));
    let name_handle = record_editor_name_handle(&h, &doc);
    assert_eq!(h.ui()[name_handle].text(), "Disk Reloaded");
    assert!(h.app().watch.pending.is_empty());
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
