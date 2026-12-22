use super::harness::*;

use crate::msg::{DocumentMsg, EditorMsg, MenuMsg, Msg};
use eostudio_core::project::{QuestDialect, QuestSource, blank_record};

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn write_small_project(dir: &Path) {
    let mut project = Project::from_preset("0.3.x", "Recovery Test Project").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut record = blank_record(&schema);
    record.insert("name".into(), Value::Str("Wooden Sword".to_owned()));
    project.insert_record("items", key("wooden_sword"), record);
    project
        .lock
        .insert_if_missing("items", key("wooden_sword"), 1)
        .expect("lock id");
    project.mark_lock_dirty();
    project
        .save(&NativeFs, &dir.to_string_lossy())
        .expect("save");
}

fn open_fixture(label: &str) -> (Harness<App>, TempDir, PathBuf, PathBuf, TestHooks) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    write_small_project(&project_dir);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "project open", |app| app.open.is_some());
    let _ = h.render();
    (h, temp, config, project_dir, hooks)
}

fn reopen(config: &Path, project_dir: &Path) -> (Harness<App>, TestHooks) {
    let hooks = TestHooks::set(Some(config.to_path_buf()), Some(project_dir.to_path_buf()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "project open", |app| app.open.is_some());
    let _ = h.render();
    (h, hooks)
}

fn wait_until(h: &mut Harness<App>, label: &str, mut check: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(40));
    }
}

fn dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn open_item(h: &mut Harness<App>, name: &str) {
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: key("wooden_sword"),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: name.to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
}

fn app_record_name(h: &Harness<App>) -> Option<String> {
    let project = &h.app().open.as_ref()?.project;
    match project
        .tables
        .get("items")?
        .get(&key("wooden_sword"))?
        .get("name")?
    {
        Value::Str(name) => Some(name.clone()),
        _ => None,
    }
}

fn disk_record_name(project_dir: &Path) -> String {
    fs::read_to_string(project_dir.join("items/wooden_sword.toml")).expect("record file")
}

#[test]
fn recovery_timer_writes_snapshot_and_restore_puts_back_unsaved_edits() {
    let (mut h, temp, config, project_dir, hooks) = open_fixture("r2-recovery-restore");
    open_item(&mut h, "Recovered Sword");
    assert_eq!(app_record_name(&h).as_deref(), Some("Recovered Sword"));
    assert!(
        !disk_record_name(&project_dir).contains("Recovered Sword"),
        "edit is unsaved"
    );

    // The debounce timer writes a snapshot a few seconds after the edit.
    h.run_timers_after(Duration::from_millis(3100));
    let _ = h.render();
    wait_until(&mut h, "recovery snapshot after edit", |_| {
        !crate::recovery::session_dirs_for_test(&project_dir).is_empty()
    });
    let sessions = crate::recovery::session_dirs_for_test(&project_dir);
    assert_eq!(sessions.len(), 1);
    let state = fs::read_to_string(sessions[0].join("state.toml")).expect("snapshot state");
    assert!(state.contains("items/wooden_sword.toml"), "{state}");
    assert!(
        !state.contains("eostudio.toml"),
        "only changed items are snapshotted: {state}"
    );
    // Recovery data lives outside the project folder.
    assert!(!project_dir.join(".eostudio").exists());

    // Simulate a crash and reopen the same project.
    crate::recovery::simulate_crash_for_test(h.app());
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer(), "restore dialog is offered");
    assert!(dialog_button(&mut h2, "Restore").is_some());
    assert!(dialog_button(&mut h2, "Discard").is_some());
    assert!(dialog_button(&mut h2, "Decide Later").is_some());
    let rows = h2.app().recovery_offer_rows();
    assert!(
        rows.iter()
            .any(|(name, time)| name.contains("Wooden Sword") && time.contains("UTC")),
        "{rows:?}"
    );

    // Enter activates the default Restore button (keyboard alone).
    h2.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h2.render();
    wait_until(&mut h2, "restore applied", |app| {
        !app.recovery_has_offer()
            && app.open.as_ref().is_some_and(|open| {
                open.project
                    .tables
                    .get("items")
                    .and_then(|records| records.get(&key("wooden_sword")))
                    .and_then(|record| record.get("name"))
                    == Some(&Value::Str("Recovered Sword".to_owned()))
            })
    });
    assert_eq!(app_record_name(&h2).as_deref(), Some("Recovered Sword"));
    assert!(h2.app().open.as_ref().unwrap().project.is_dirty());
    assert!(
        !disk_record_name(&project_dir).contains("Recovered Sword"),
        "restoring writes nothing to the project until Save"
    );
    assert!(
        crate::recovery::session_dirs_for_test(&project_dir)
            .iter()
            .all(|dir| dir != &sessions[0]),
        "the restored crash folder was removed"
    );

    // Saving writes the restored edit and removes recovery data.
    h2.send(Msg::Menu(MenuMsg::Save));
    let _ = h2.render();
    wait_until(&mut h2, "save completes", |app| {
        app.open
            .as_ref()
            .is_some_and(|open| !open.project.is_dirty())
    });
    assert!(disk_record_name(&project_dir).contains("Recovered Sword"));
    wait_until(&mut h2, "recovery cleared after save", |_| {
        crate::recovery::session_dirs_for_test(&project_dir).is_empty()
    });
    drop(hooks2);
    drop(temp);
}

#[test]
fn recovery_decide_later_keeps_data_and_discard_removes_it() {
    let (mut h, temp, config, project_dir, hooks) = open_fixture("r2-recovery-later");
    open_item(&mut h, "Later Sword");
    h.run_timers_after(Duration::from_millis(3100));
    let _ = h.render();
    wait_until(&mut h, "snapshot", |_| {
        !crate::recovery::session_dirs_for_test(&project_dir).is_empty()
    });
    crate::recovery::simulate_crash_for_test(h.app());
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer());
    // Escape is Decide Later: the dialog closes and the data stays for next time.
    h2.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h2.render();
    assert!(!h2.app().recovery_has_offer());
    assert!(!crate::recovery::session_dirs_for_test(&project_dir).is_empty());
    h2.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h2.render();
    drop(h2);
    drop(hooks2);

    let (mut h3, hooks3) = reopen(&config, &project_dir);
    let _ = h3.render();
    assert!(h3.app().recovery_has_offer(), "offered again next open");
    // Keyboard: Tab from Restore moves to Discard, Enter discards.
    h3.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h3.render();
    h3.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h3.render();
    wait_until(&mut h3, "discard closes dialog", |app| {
        !app.recovery_has_offer()
    });
    assert!(
        crate::recovery::session_dirs_for_test(&project_dir).is_empty(),
        "Discard removed the recovery data"
    );
    drop(hooks3);
    drop(temp);
}

#[test]
fn recovery_ignores_damaged_data_unsafe_paths_and_other_live_windows() {
    let temp = TempDir::new("r2-recovery-damaged");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    write_small_project(&project_dir);
    let hash = {
        // Create one app once to learn the project's recovery folder, then close it cleanly.
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
        wait_until(&mut h, "open", |app| app.open.is_some());
        h.send(Msg::Menu(MenuMsg::CloseProject));
        let _ = h.render();
        drop(h);
        crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir")
    };
    let project_canonical = settings::Settings::project_key(&project_dir);
    // Damaged state file.
    let damaged = hash.join("999999-1-1");
    fs::create_dir_all(damaged.join("files")).expect("damaged dir");
    fs::write(damaged.join("state.toml"), "this is = not toml").expect("write damaged");
    // Unsafe item path.
    let unsafe_dir = hash.join("999999-1-2");
    fs::create_dir_all(unsafe_dir.join("files")).expect("unsafe dir");
    fs::write(
        unsafe_dir.join("state.toml"),
        format!(
            "version = 1\nproject = \"{}\"\nsession = \"999999-1-2\"\npid = 999999\nsaved_at = 10\n\n[[items]]\npath = \"../escape.toml\"\nbase_hash = \"\"\ndeleted = false\nsize = 0\n",
            project_canonical.replace('\\', "\\\\")
        ),
    )
    .expect("write unsafe state");
    fs::write(unsafe_dir.join("files/0.bin"), b"").expect("write payload");

    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "project opens despite damaged recovery", |app| {
        app.open.is_some()
    });
    let _ = h.render();
    assert!(!h.app().recovery_has_offer(), "damaged data is not offered");
    let output = h.app().output_lines.join("\n");
    assert!(output.contains("damaged recovery data"), "{output}");
    assert!(output.contains("unsafe path"), "{output}");
    assert!(!project_dir.join("escape.toml").exists());
    drop(h);
    drop(hooks);

    // Two live windows on the same project do not offer or delete each other's data.
    let (mut app1, _hooks1) = reopen(&config, &project_dir);
    open_item(&mut app1, "Window One");
    wait_until(&mut app1, "snapshot", |_| {
        !crate::recovery::session_dirs_for_test(&project_dir).is_empty()
    });
    let before = crate::recovery::session_dirs_for_test(&project_dir);
    let (mut app2, hooks2) = reopen(&config, &project_dir);
    let _ = app2.render();
    assert!(
        !app2.app().recovery_has_offer(),
        "a live window's session is not offered to another window"
    );
    app2.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = app2.render();
    drop(app2);
    drop(hooks2);
    assert!(
        before.iter().all(|dir| dir.exists()),
        "closing the second window did not delete the first window's recovery data"
    );
    crate::recovery::simulate_crash_for_test(app1.app());
    drop(app1);
    drop(temp);
}

#[test]
fn recovery_includes_quest_and_client_text_edits() {
    let temp = TempDir::new("r2-recovery-text");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    {
        let mut project = Project::from_preset("0.3.x", "Recovery Text").expect("preset");
        project.insert_quest(
            key("intro"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project.insert_client_file(
            "help/guide.txt".to_owned(),
            b"<title>Guide</title>\n".to_vec(),
        );
        project
            .save(&NativeFs, &project_dir.to_string_lossy())
            .expect("save");
    }
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    // Edit the quest source via the document keystroke path.
    let quest_key = key("intro");
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Quest(
        quest_key.clone(),
    ))));
    let _ = h.render();
    let text_doc = {
        let doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::Quest(quest_key.clone()))
            .expect("quest doc");
        doc.quest.as_ref().expect("quest state").memo
    };
    let new_text = "state Start\n{\n\taction End()\n}\n".to_owned();
    h.ui()[text_doc].set_text(new_text.clone());
    h.send(Msg::Quest(crate::msg::QuestMsg::TextChanged {
        doc: DocKey::Quest(quest_key.clone()),
        text: new_text.clone(),
    }));
    let _ = h.render();
    // Edit a help page through its client-file command.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(
        "help/guide.txt".to_owned(),
    ))));
    let _ = h.render();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: DocKey::Text("help/guide.txt".to_owned()),
        command: Command::SetClientFile {
            path: "client/help/guide.txt".to_owned(),
            before: Some(b"<title>Guide</title>\n".to_vec()),
            after: Some(b"<title>New Guide</title>\n".to_vec()),
        },
        coalesce: false,
    }));
    let _ = h.render();
    assert!(h.app().has_unsaved_changes());
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    let dir = crate::recovery::session_dirs_for_test(&project_dir)
        .into_iter()
        .next()
        .expect("session dir");
    let state = fs::read_to_string(dir.join("state.toml")).expect("state");
    assert!(state.contains("quests/intro.oqf"), "{state}");
    assert!(state.contains("client/help/guide.txt"), "{state}");
    crate::recovery::simulate_crash_for_test(h.app());
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer());
    h2.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h2.render();
    wait_until(&mut h2, "restore text edits", |app| {
        app.open.as_ref().is_some_and(|open| {
            open.project
                .quests
                .get(&quest_key)
                .is_some_and(|quest| quest.text == new_text)
                && open
                    .project
                    .client_files
                    .get("help/guide.txt")
                    .is_some_and(|bytes| bytes == b"<title>New Guide</title>\n")
        })
    });
    assert!(
        fs::read_to_string(project_dir.join("quests/intro.oqf"))
            .unwrap()
            .contains("state Start")
    );
    drop(hooks2);
    drop(temp);
}
