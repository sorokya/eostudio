use super::harness::*;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::msg::{DocumentMsg, EditorMsg, MenuMsg, Msg, QuestMsg, RecoveryMsg, WatchMsg};
use eostudio_core::edit::{Command, GfxSnapshot};
use eostudio_core::map_model;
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

fn crash(h: &mut Harness<App>) {
    h.send(Msg::Recovery(RecoveryMsg::CrashForTest));
    let _ = h.render();
}

fn newest_state_text(session_dir: &Path) -> String {
    let snapshot =
        crate::recovery::newest_snapshot_dir_for_test(session_dir).expect("newest snapshot dir");
    fs::read_to_string(snapshot.join("state.toml")).expect("snapshot state")
}

/// True once a session folder holds a complete snapshot. The session folder
/// itself appears earlier, while the snapshot is still being written.
fn has_complete_snapshot(project_dir: &Path) -> bool {
    crate::recovery::session_dirs_for_test(project_dir)
        .iter()
        .any(|dir| crate::recovery::newest_snapshot_dir_for_test(dir).is_some())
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
        has_complete_snapshot(&project_dir)
    });
    let sessions = crate::recovery::session_dirs_for_test(&project_dir);
    assert_eq!(sessions.len(), 1);
    let state = newest_state_text(&sessions[0]);
    assert!(state.contains("items/wooden_sword.toml"), "{state}");
    assert!(
        !state.contains("eostudio.toml"),
        "only changed items are snapshotted: {state}"
    );
    // Recovery data lives outside the project folder.
    assert!(!project_dir.join(".eostudio").exists());

    // Simulate a crash and reopen the same project.
    crash(&mut h);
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
        rows.iter().any(|(name, time)| name.contains("Wooden Sword")
            && (time.contains("ago") || time.contains("just now"))
            && !time.contains("UTC")),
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
    wait_until(
        &mut h2,
        "old crash folder removed after fresh snapshot",
        |_| {
            crate::recovery::session_dirs_for_test(&project_dir)
                .iter()
                .all(|dir| dir != &sessions[0])
        },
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
    wait_until(&mut h, "snapshot", |_| has_complete_snapshot(&project_dir));
    crash(&mut h);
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
    let damaged_snap = damaged.join("snap-00000000000000000010-00000000000000000001");
    fs::create_dir_all(damaged_snap.join("files")).expect("damaged dir");
    fs::write(damaged_snap.join("state.toml"), "this is = not toml").expect("write damaged");
    // Unsafe item path.
    let unsafe_dir = hash.join("999999-1-2");
    let unsafe_snap = unsafe_dir.join("snap-00000000000000000010-00000000000000000001");
    fs::create_dir_all(unsafe_snap.join("files")).expect("unsafe dir");
    fs::write(
        unsafe_snap.join("state.toml"),
        format!(
            "version = 1\nproject = \"{}\"\nsession = \"999999-1-2\"\npid = 999999\nsaved_at = 10\n\n[[items]]\npath = \"../escape.toml\"\nbase_hash = \"\"\ndeleted = false\nsize = 0\n",
            project_canonical.replace('\\', "\\\\")
        ),
    )
    .expect("write unsafe state");
    fs::write(unsafe_snap.join("files/0.bin"), b"").expect("write payload");

    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "project opens despite damaged recovery", |app| {
        app.open.is_some()
    });
    let _ = h.render();
    assert!(!h.app().recovery_has_offer(), "damaged data is not offered");
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("damaged recovery") || output.contains("Skipped damaged recovery"),
        "{output}"
    );
    assert!(output.contains("unsafe path"), "{output}");
    assert!(!project_dir.join("escape.toml").exists());
    drop(h);
    drop(hooks);

    // Two live windows on the same project do not offer or delete each other's data.
    let (mut app1, _hooks1) = reopen(&config, &project_dir);
    open_item(&mut app1, "Window One");
    wait_until(&mut app1, "snapshot", |_| {
        has_complete_snapshot(&project_dir)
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
    crash(&mut app1);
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
    let state = newest_state_text(&dir);
    assert!(state.contains("quests/intro.oqf"), "{state}");
    assert!(state.contains("client/help/guide.txt"), "{state}");
    crash(&mut h);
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

fn write_two_item_project(dir: &Path, items: &[(&str, &str)], map: bool, gfx: bool) {
    let mut project = Project::from_preset("0.3.x", "Recovery Test Project").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    for (index, (name, display)) in items.iter().enumerate() {
        let mut record = blank_record(&schema);
        record.insert("name".into(), Value::Str((*display).to_owned()));
        let record_key = key(name);
        project.insert_record("items", record_key.clone(), record);
        project
            .lock
            .insert_if_missing("items", record_key, (index + 1) as u32)
            .expect("lock id");
    }
    if map {
        let map_schema = project.map_schema().expect("map schema").clone();
        let mut doc = map_model::MapDocument::empty(&map_schema);
        map_model::set_map_name(&mut doc, &map_schema, "Arena");
        map_model::set_map_size(&mut doc, &map_schema, 8, 8);
        project.insert_map_document(key("arena"), doc);
    }
    if gfx {
        let image = eostudio_egf::bitmap::Rgba8Image::new(1, 1, vec![255, 0, 0, 255]).expect("img");
        let png = eostudio_egf::png::encode_png(&image).expect("png");
        project.gfx_insert_png(
            "gfx023",
            1,
            png,
            eostudio_egf::bitmap::BitmapFormat::default_new(),
        );
    }
    project.mark_lock_dirty();
    project
        .save(&NativeFs, &dir.to_string_lossy())
        .expect("save");
}

fn quote(value: &str) -> String {
    toml::Value::String(value.to_owned()).to_string()
}

type SyntheticItem<'a> = (&'a str, Option<&'a [u8]>, bool, Option<&'a str>);

fn write_synthetic_snapshot(
    session_dir: &Path,
    session_name: &str,
    project_path: &str,
    pid: u32,
    saved_at: u64,
    items: &[SyntheticItem<'_>],
) -> PathBuf {
    let snapshot = session_dir.join(format!(
        "snap-{saved_at:020}-{:020}",
        crate::recovery::session_counter_for_test()
    ));
    fs::create_dir_all(snapshot.join("files")).expect("snapshot dir");
    let mut state = format!(
        "version = 1\nproject = {}\nsession = {}\npid = {pid}\nsaved_at = {saved_at}\n",
        quote(project_path),
        quote(session_name)
    );
    for (index, (path, bytes, deleted, base)) in items.iter().enumerate() {
        state.push_str("\n[[items]]\n");
        state.push_str(&format!("path = {}\n", quote(path)));
        if let Some(base) = base {
            state.push_str(&format!("base_hash = {}\n", quote(base)));
        }
        state.push_str(&format!("deleted = {deleted}\n"));
        let size = bytes.map_or(0, |bytes| bytes.len());
        state.push_str(&format!("size = {size}\n"));
        if let Some(bytes) = bytes {
            fs::write(snapshot.join("files").join(format!("{index}.bin")), bytes).expect("payload");
        }
    }
    fs::write(snapshot.join("state.toml"), state).expect("state");
    snapshot
}

fn valid_item_bytes(project_dir: &Path, item: &str, new_name: &str) -> Vec<u8> {
    let text = fs::read_to_string(project_dir.join(format!("items/{item}.toml")))
        .expect("item toml")
        .replace("Old Name", new_name)
        .replace("Good Name", new_name)
        .replace("Bad Name", new_name)
        .replace("Wooden Sword", new_name);
    text.into_bytes()
}

#[test]
fn recovery_restores_map_paint_deleted_and_new_records_as_unsaved_edits() {
    let temp = TempDir::new("r2-recovery-all-edits");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(
        &project_dir,
        &[("old", "Old Name"), ("delete_me", "Delete Me")],
        true,
        true,
    );
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();

    // Record edit.
    let old_doc = DocKey::Record {
        table: "items".to_owned(),
        key: key("old"),
    };
    h.send(Msg::Document(DocumentMsg::Open(old_doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: old_doc.clone(),
        path: FieldPath::new("name"),
        value: "Edited Old".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    // Delete a record.
    let delete_doc = DocKey::Record {
        table: "items".to_owned(),
        key: key("delete_me"),
    };
    h.send(Msg::Document(DocumentMsg::Open(delete_doc.clone())));
    let _ = h.render();
    let delete_command = {
        let project = h.app().open.as_ref().unwrap().project.clone();
        edit::delete_record_command(&project, "items", &key("delete_me")).expect("delete command")
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: delete_doc,
        command: delete_command,
        coalesce: false,
    }));
    let _ = h.render();
    // New record.
    let schema = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema("items")
        .unwrap()
        .clone();
    let mut new_record = blank_record(&schema);
    new_record.insert("name".into(), Value::Str("Brand New".into()));
    h.send(Msg::Command(CommandMsg::Apply {
        doc: old_doc,
        command: Command::CreateRecord {
            table: "items".to_owned(),
            key: key("new_item"),
            record: new_record,
            attached: Vec::new(),
            reserved_id: None,
        },
        coalesce: false,
    }));
    let _ = h.render();
    // Map edit.
    let map_doc = DocKey::Map(key("arena"));
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    let _ = h.render();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: map_doc,
        command: Command::SetMapGraphicTile {
            key: key("arena"),
            layer: "ground".to_owned(),
            x: 2,
            y: 3,
            old: None,
            new: Some(101),
        },
        coalesce: false,
    }));
    let _ = h.render();
    // Paint stroke on a bitmap.
    let gfx_doc = DocKey::Gfx("gfx023".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(gfx_doc.clone())));
    let _ = h.render();
    let before_png = fs::read(project_dir.join("gfx/gfx023/1.png")).expect("before png");
    let img = eostudio_egf::bitmap::Rgba8Image::new(1, 1, vec![0, 0, 255, 255]).expect("img");
    let after_png = eostudio_egf::png::encode_png(&img).expect("png");
    h.send(Msg::Command(CommandMsg::Apply {
        doc: gfx_doc,
        command: Command::SetGfxBitmap {
            file: "gfx023".to_owned(),
            id: 1,
            before: Some(GfxSnapshot {
                png: before_png.clone(),
                format: eostudio_egf::bitmap::BitmapFormat::default_new(),
            }),
            after: Some(GfxSnapshot {
                png: after_png.clone(),
                format: eostudio_egf::bitmap::BitmapFormat::default_new(),
            }),
            layers_before: Vec::new(),
        },
        coalesce: false,
    }));
    let _ = h.render();
    assert!(h.app().has_unsaved_changes());
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    let session = crate::recovery::session_dirs_for_test(&project_dir)
        .into_iter()
        .next()
        .expect("session");
    let state = newest_state_text(&session);
    for path in [
        "items/old.toml",
        "items/delete_me.toml",
        "items/new_item.toml",
        "maps/arena.toml",
        "gfx/gfx023/1.png",
    ] {
        assert!(state.contains(path), "snapshot misses {path}: {state}");
    }
    assert!(state.contains("deleted = true"), "{state}");
    crash(&mut h);
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer());
    h2.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h2.render();
    wait_until(&mut h2, "all recovered edits applied", |app| {
        !app.recovery_has_offer()
            && app.open.as_ref().is_some_and(|open| {
                let project = &open.project;
                let old_ok = project
                    .tables
                    .get("items")
                    .and_then(|items| items.get(&key("old")))
                    .and_then(|record| record.get("name"))
                    == Some(&Value::Str("Edited Old".into()));
                let deleted = !project
                    .tables
                    .get("items")
                    .is_some_and(|items| items.contains_key(&key("delete_me")));
                let created = project
                    .tables
                    .get("items")
                    .and_then(|items| items.get(&key("new_item")))
                    .and_then(|record| record.get("name"))
                    == Some(&Value::Str("Brand New".into()));
                let map_ok = project
                    .map_documents
                    .get(&key("arena"))
                    .and_then(|map| map.graphic_layers.get("ground"))
                    .is_some_and(|layer| {
                        layer.rows.iter().any(|row| {
                            row.y == 3
                                && row
                                    .tiles
                                    .iter()
                                    .any(|tile| tile.x == 2 && tile.graphic == 101)
                        })
                    });
                old_ok && deleted && created && map_ok
            })
    });
    let png_now = h2
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .gfx_png_bytes(&NativeFs, &project_dir.to_string_lossy(), "gfx023", 1)
        .expect("restored png");
    assert_eq!(png_now, after_png, "paint stroke restored");
    // Nothing written to disk until Save.
    assert!(
        fs::read_to_string(project_dir.join("items/old.toml"))
            .unwrap()
            .contains("Old Name")
    );
    assert!(project_dir.join("items/delete_me.toml").exists());
    assert!(!project_dir.join("items/new_item.toml").exists());
    assert_eq!(
        fs::read(project_dir.join("gfx/gfx023/1.png")).unwrap(),
        before_png
    );
    assert!(h2.app().open.as_ref().unwrap().project.is_dirty());
    drop(hooks2);
    drop(temp);
}

#[test]
fn recovery_restore_failure_keeps_folder_writes_fresh_snapshot_and_reports_plainly() {
    let temp = TempDir::new("r2-recovery-restore-fail");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(
        &project_dir,
        &[("good", "Good Name"), ("bad", "Bad Name")],
        false,
        false,
    );
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let good_bytes = valid_item_bytes(&project_dir, "good", "Restored Good");
    let bad_bytes = b"name = [broken toml\n".to_vec();
    let session = hash.join("dead-fail-1");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_synthetic_snapshot(
        &session,
        "dead-fail-1",
        &canonical,
        999_999,
        now.saturating_sub(130),
        &[
            ("items/good.toml", Some(&good_bytes), false, None),
            ("items/bad.toml", Some(&bad_bytes), false, None),
        ],
    );
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open with recovery offer", |app| app.open.is_some());
    let _ = h.render();
    assert!(h.app().recovery_has_offer());
    let list = h
        .find::<bevel::ListView<Msg>>("Recovered items")
        .expect("recovered items list");
    let rect = h.widget_rect(list).expect("list rect");
    let widths: i32 = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .sum();
    assert!(
        widths <= rect.width - 2,
        "columns fit without a horizontal scroll bar: {widths} in {}",
        rect.width
    );
    let rows = h.app().recovery_offer_rows();
    assert!(
        rows.iter().any(|(_, time)| time.contains("2 minutes ago")),
        "{rows:?}"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    wait_until(&mut h, "partial restore completes", |app| {
        !app.recovery_has_offer()
            && app.open.as_ref().is_some_and(|open| {
                open.project
                    .tables
                    .get("items")
                    .and_then(|items| items.get(&key("good")))
                    .and_then(|record| record.get("name"))
                    == Some(&Value::Str("Restored Good".into()))
            })
    });
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("Restored 1 recovered item as unsaved edits"),
        "{output}"
    );
    assert!(
        output.contains("1 item could not be restored: Bad"),
        "{output}"
    );
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Could not restore 1 recovered item")),
        "{labels:?}"
    );
    // Old folder stays because one of its items failed; a fresh snapshot of
    // the restored state is written in the current session.
    wait_until(&mut h, "fresh snapshot written for restored item", |_| {
        crate::recovery::session_dirs_for_test(&project_dir)
            .iter()
            .filter(|dir| *dir != &session)
            .any(|dir| crate::recovery::newest_snapshot_dir_for_test(dir).is_some())
    });
    assert!(session.exists(), "failed item's session folder is kept");
    let current = crate::recovery::session_dirs_for_test(&project_dir)
        .into_iter()
        .find(|dir| dir != &session)
        .expect("current session snapshot");
    assert!(newest_state_text(&current).contains("items/good.toml"));
    drop(h);
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_offers_session_when_recorded_pid_is_alive_but_lock_is_free() {
    let temp = TempDir::new("r2-recovery-reused-pid");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(&project_dir, &[("good", "Good Name")], false, false);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let session = hash.join("reused-pid-1");
    fs::create_dir_all(&session).expect("session dir");
    // Old lock file, unlocked (no live window holds it), and a recorded pid
    // that is alive in this very process.
    fs::write(hash.join("reused-pid-1.lock"), b"12345").expect("unused lock");
    let bytes = valid_item_bytes(&project_dir, "good", "Recovered After Reboot");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_synthetic_snapshot(
        &session,
        "reused-pid-1",
        &canonical,
        std::process::id(),
        now.saturating_sub(70),
        &[("items/good.toml", Some(&bytes), false, None)],
    );
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    assert!(
        h.app().recovery_has_offer(),
        "a stale lock whose recorded pid is alive must still be offered"
    );
    let rows = h.app().recovery_offer_rows();
    assert!(
        rows.iter().any(|(_, time)| time.contains("1 minute ago")),
        "{rows:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    drop(h);
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_picks_newest_complete_snapshot_and_cleans_dead_temp_folders() {
    let temp = TempDir::new("r2-recovery-newest-complete");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(&project_dir, &[("good", "Good Name")], false, false);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let session = hash.join("dead-complete-1");
    fs::create_dir_all(&session).expect("session dir");
    let old_bytes = valid_item_bytes(&project_dir, "good", "Older Complete");
    write_synthetic_snapshot(
        &session,
        "dead-complete-1",
        &canonical,
        999_999,
        100,
        &[("items/good.toml", Some(&old_bytes), false, None)],
    );
    let newer = session.join("snap-00000000000000000200-00000000000000000002");
    fs::create_dir_all(newer.join("files")).expect("newer dir");
    fs::write(newer.join("state.toml"), "this is not toml = =").expect("bad newer state");
    fs::write(newer.join("files/0.bin"), &old_bytes).expect("newer payload");
    let temp_dir = session.join(".tmp-dead-abandoned");
    fs::create_dir_all(temp_dir.join("files")).expect("temp dir");
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    assert!(
        h.app().recovery_has_offer(),
        "older complete snapshot offered"
    );
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("damaged recovery snapshot"),
        "damaged newer snapshot is reported: {output}"
    );
    assert!(
        !temp_dir.exists(),
        "abandoned temp folder of dead session cleaned"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    wait_until(&mut h, "older complete snapshot restored", |app| {
        app.open.as_ref().is_some_and(|open| {
            open.project
                .tables
                .get("items")
                .and_then(|items| items.get(&key("good")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Older Complete".into()))
        })
    });
    drop(h);
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_after_save_with_unsaved_excluded_reschedules_snapshot() {
    let (mut h, temp, config, project_dir, hooks) = open_fixture("r2-recovery-after-save");
    open_item(&mut h, "Still Unsaved");
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    let sessions = crate::recovery::session_dirs_for_test(&project_dir);
    assert_eq!(sessions.len(), 1);
    assert!(newest_state_text(&sessions[0]).contains("items/wooden_sword.toml"));
    // A save that leaves excluded unsaved edits clears the stale snapshot and
    // schedules a fresh one instead of leaving nothing.
    h.send(Msg::Recovery(RecoveryMsg::AfterSaveForTest));
    let _ = h.render();
    assert!(
        crate::recovery::session_dirs_for_test(&project_dir).is_empty(),
        "old snapshot is cleared"
    );
    h.run_timers_after(Duration::from_millis(3100));
    let _ = h.render();
    wait_until(&mut h, "rescheduled snapshot exists", |_| {
        has_complete_snapshot(&project_dir)
    });
    let session = crate::recovery::session_dirs_for_test(&project_dir)
        .into_iter()
        .next()
        .unwrap();
    let state = newest_state_text(&session);
    assert!(state.contains("items/wooden_sword.toml"), "{state}");
    let payload = fs::read(
        crate::recovery::newest_snapshot_dir_for_test(&session)
            .unwrap()
            .join("files/0.bin"),
    )
    .unwrap();
    assert!(String::from_utf8_lossy(&payload).contains("Still Unsaved"));
    let _ = config;
    drop(hooks);
    drop(temp);
}

fn set_snapshot_hold(h: &mut Harness<App>, hold: Option<Arc<AtomicBool>>) {
    h.send(Msg::Recovery(RecoveryMsg::SetSnapshotHoldForTest(hold)));
    let _ = h.render();
}

#[test]
fn recovery_restores_unencodable_quest_text_from_utf8_snapshot() {
    let temp = TempDir::new("r2-recovery-utf8-quest");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    {
        let mut project = Project::from_preset("0.3.x", "Recovery UTF8").expect("preset");
        project.insert_quest(
            key("intro"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project
            .save(&NativeFs, &project_dir.to_string_lossy())
            .expect("save");
    }
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let quest_key = key("intro");
    let doc_key = DocKey::Quest(quest_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
    let _ = h.render();
    let unicode = "state Start\n{\n\t// arrow \u{2192} emoji \u{1F600}\n}\n";
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: doc_key,
        text: unicode.to_owned(),
    }));
    let _ = h.render();
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    let session = crate::recovery::session_dirs_for_test(&project_dir)
        .into_iter()
        .next()
        .expect("session");
    let state = newest_state_text(&session);
    assert!(state.contains("quests/intro.oqf"), "{state}");
    assert!(state.contains("utf8 = true"), "{state}");
    crash(&mut h);
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer());
    h2.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h2.render();
    wait_until(&mut h2, "utf-8 quest restored", |app| {
        !app.recovery_has_offer()
            && app.open.as_ref().is_some_and(|open| {
                open.project
                    .quests
                    .get(&quest_key)
                    .is_some_and(|quest| quest.text == unicode)
            })
    });
    assert!(h2.app().open.as_ref().unwrap().project.is_dirty());
    assert_eq!(
        fs::read_to_string(project_dir.join("quests/intro.oqf")).unwrap(),
        "state Start\n{\n}\n"
    );
    drop(hooks2);
    drop(temp);
}

#[test]
fn recovery_logs_unsafe_dirty_file_it_cannot_snapshot() {
    let temp = TempDir::new("r2-recovery-warning");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    write_small_project(&project_dir);
    {
        let mut project = Project::load(&NativeFs, &project_dir.to_string_lossy()).expect("load");
        project.insert_client_file("help/guide.txt".to_owned(), b"guide".to_vec());
        project
            .save(&NativeFs, &project_dir.to_string_lossy())
            .expect("save client");
    }
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    let doc = DocKey::Text("help/guide.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Command(CommandMsg::Apply {
        doc,
        command: Command::SetClientFile {
            path: "client/../escape.txt".to_owned(),
            before: None,
            after: Some(b"escaped".to_vec()),
        },
        coalesce: false,
    }));
    let _ = h.render();
    assert!(h.app().has_unsaved_changes());
    h.run_timers_after(Duration::from_millis(3100));
    let _ = h.render();
    wait_until(&mut h, "warning logged", |app| {
        app.output_lines
            .iter()
            .any(|line| line.contains("Recovery snapshot skipped client/../escape.txt"))
    });
    let state = crate::recovery::session_dirs_for_test(&project_dir);
    assert!(state.is_empty(), "unsafe item made no snapshot: {state:?}");
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_partial_restore_keeps_only_failed_item_after_snapshot_and_save() {
    let temp = TempDir::new("r2-recovery-partial-prune");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(
        &project_dir,
        &[("good", "Good Name"), ("bad", "Bad Name")],
        false,
        false,
    );
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let good_bytes = valid_item_bytes(&project_dir, "good", "Restored Good");
    let good_base = eostudio_core::project::hash_bytes(
        &fs::read(project_dir.join("items/good.toml")).expect("good disk"),
    );
    let bad_bytes = b"name = [broken toml\n".to_vec();
    let session = hash.join("dead-partial-1");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_synthetic_snapshot(
        &session,
        "dead-partial-1",
        &canonical,
        999_999,
        now.saturating_sub(90),
        &[
            (
                "items/good.toml",
                Some(&good_bytes),
                false,
                Some(&good_base),
            ),
            ("items/bad.toml", Some(&bad_bytes), false, None),
        ],
    );
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    wait_until(&mut h, "fresh snapshot trims kept folder", |_| {
        let state = newest_state_text(&session);
        state.contains("items/bad.toml") && !state.contains("items/good.toml")
    });
    assert!(session.exists());
    // Save the restored good item, then reopen: only the failed item is offered.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    wait_until(&mut h, "save completes", |app| {
        app.open
            .as_ref()
            .is_some_and(|open| !open.project.is_dirty())
    });
    assert!(
        !crate::recovery::session_dirs_for_test(&project_dir)
            .iter()
            .any(|dir| dir != &session),
        "current session snapshot cleared after save"
    );
    crash(&mut h);
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer());
    let rows = h2.app().recovery_offer_rows();
    assert_eq!(rows.len(), 1, "only the failed item is offered: {rows:?}");
    assert!(
        rows[0].0.to_ascii_lowercase().contains("bad"),
        "failed item offered: {rows:?}"
    );
    drop(hooks2);
    drop(temp);
}

#[test]
fn recovery_save_before_snapshot_finishes_removes_restored_folder() {
    let temp = TempDir::new("r2-recovery-save-first");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(&project_dir, &[("good", "Good Name")], false, false);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let good_bytes = valid_item_bytes(&project_dir, "good", "Restored Good");
    let base = eostudio_core::project::hash_bytes(
        &fs::read(project_dir.join("items/good.toml")).expect("good disk"),
    );
    let session = hash.join("dead-save-first-1");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_synthetic_snapshot(
        &session,
        "dead-save-first-1",
        &canonical,
        999_999,
        now.saturating_sub(60),
        &[("items/good.toml", Some(&good_bytes), false, Some(&base))],
    );
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    let hold = Arc::new(AtomicBool::new(true));
    set_snapshot_hold(&mut h, Some(hold.clone()));
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    wait_until(&mut h, "item restored", |app| {
        app.open.as_ref().is_some_and(|open| {
            open.project
                .tables
                .get("items")
                .and_then(|items| items.get(&key("good")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Restored Good".into()))
        })
    });
    assert!(
        session.exists(),
        "old folder kept while snapshot is unfinished"
    );
    // An edited tab must not make the complete save look like a partial one.
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: key("good"),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Edited Good".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    assert!(h.app().documents.iter().any(|document| document.dirty));
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    wait_until(&mut h, "complete save removes restored folder", |_| {
        !session.exists()
    });
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let _ = h.render();
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_failed_save_keeps_restored_folder() {
    let temp = TempDir::new("r2-recovery-failed-save");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(&project_dir, &[("good", "Good Name")], false, false);
    {
        let mut project = Project::load(&NativeFs, &project_dir.to_string_lossy()).expect("load");
        project.insert_quest(
            key("intro"),
            QuestSource {
                dialect: QuestDialect::Original,
                text: "state Start\n{\n}\n".to_owned(),
            },
        );
        project
            .save(&NativeFs, &project_dir.to_string_lossy())
            .expect("save quest");
    }
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let good_bytes = valid_item_bytes(&project_dir, "good", "Restored Good");
    let base = eostudio_core::project::hash_bytes(
        &fs::read(project_dir.join("items/good.toml")).expect("good disk"),
    );
    let session = hash.join("dead-failed-save-1");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_synthetic_snapshot(
        &session,
        "dead-failed-save-1",
        &canonical,
        999_999,
        now.saturating_sub(60),
        &[("items/good.toml", Some(&good_bytes), false, Some(&base))],
    );
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    let hold = Arc::new(AtomicBool::new(true));
    set_snapshot_hold(&mut h, Some(hold.clone()));
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    wait_until(&mut h, "item restored", |app| {
        app.open.as_ref().is_some_and(|open| {
            open.project
                .tables
                .get("items")
                .and_then(|items| items.get(&key("good")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Restored Good".into()))
        })
    });
    let quest_key = key("intro");
    let quest_doc = DocKey::Quest(quest_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    let _ = h.render();
    h.send(Msg::Quest(QuestMsg::TextChanged {
        doc: quest_doc,
        text: "state Start\n{\n\t// arrow \u{2192}\n}\n".to_owned(),
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let output = h.app().output_lines.join("\n");
    assert!(output.contains("Save failed"), "{output}");
    assert!(
        session.exists(),
        "a failed save keeps the fully restored crash folder"
    );
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    wait_until(&mut h, "deferred snapshot finishes cleanly", |_| {
        !session.exists()
    });
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_cancelled_save_keeps_restored_folder() {
    let temp = TempDir::new("r2-recovery-cancelled-save");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_two_item_project(&project_dir, &[("good", "Good Name")], false, false);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let hash = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    let canonical = settings::Settings::project_key(&project_dir);
    let good_bytes = valid_item_bytes(&project_dir, "good", "Restored Good");
    let base = eostudio_core::project::hash_bytes(
        &fs::read(project_dir.join("items/good.toml")).expect("good disk"),
    );
    let session = hash.join("dead-cancelled-save-1");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_synthetic_snapshot(
        &session,
        "dead-cancelled-save-1",
        &canonical,
        999_999,
        now.saturating_sub(60),
        &[("items/good.toml", Some(&good_bytes), false, Some(&base))],
    );
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    let hold = Arc::new(AtomicBool::new(true));
    set_snapshot_hold(&mut h, Some(hold.clone()));
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    wait_until(&mut h, "item restored", |app| {
        app.open.as_ref().is_some_and(|open| {
            open.project
                .tables
                .get("items")
                .and_then(|items| items.get(&key("good")))
                .and_then(|record| record.get("name"))
                == Some(&Value::Str("Restored Good".into()))
        })
    });
    // Change the file on disk so Save opens the conflict dialog, then cancel.
    let disk = fs::read_to_string(project_dir.join("items/good.toml")).expect("good disk");
    fs::write(
        project_dir.join("items/good.toml"),
        format!("{disk}\n# edited elsewhere\n"),
    )
    .expect("write conflict");
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    h.send(Msg::Watch(WatchMsg::ChangedOnDiskCancel));
    let _ = h.render();
    assert!(
        session.exists(),
        "a cancelled save keeps the fully restored crash folder"
    );
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    wait_until(&mut h, "deferred snapshot finishes cleanly", |_| {
        !session.exists()
    });
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_removes_orphan_lock_files_without_session_folder() {
    let temp = TempDir::new("r2-recovery-orphan-lock");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_small_project(&project_dir);
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let dir = crate::recovery::project_recovery_dir_for_test(&project_dir).expect("recovery dir");
    fs::create_dir_all(&dir).expect("recovery dir");
    let orphan = dir.join("dead-orphan.lock");
    fs::write(&orphan, b"999999").expect("orphan lock");
    let kept_session = dir.join("dead-with-folder");
    fs::create_dir_all(&kept_session).expect("existing session folder");
    let kept_lock = dir.join("dead-with-folder.lock");
    fs::write(&kept_lock, b"999998").expect("session lock");
    let live_lock = dir.join("live-window.lock");
    fs::write(&live_lock, b"123").expect("live lock");
    let live_file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&live_lock)
        .expect("open live lock");
    #[allow(clippy::incompatible_msrv)]
    {
        live_file.try_lock().expect("hold live lock");
    }
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    let _ = h.render();
    assert!(
        !orphan.exists(),
        "orphan lock file with no session folder is removed"
    );
    assert!(
        kept_lock.exists(),
        "lock file with a session folder is kept"
    );
    assert!(
        live_lock.exists(),
        "lock file held by a live window is kept"
    );
    #[allow(clippy::incompatible_msrv)]
    {
        let _ = live_file.unlock();
    }
    drop(live_file);
    drop(hooks);
    drop(temp);
}

#[test]
#[ignore = "perf: run on the Windows host with --ignored"]
fn r2_recovery_perf_edit_during_snapshot_and_quest_keystroke() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping recovery perf: server test data missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping recovery perf: client test data missing");
        return;
    };
    let temp = TempDir::new("r2-recovery-perf");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    import_test_project_with_client(&server, &client, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open full project", |app| app.open.is_some());
    let _ = h.render();
    let item_key = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    let quest_key = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .quests
        .keys()
        .next()
        .cloned()
        .expect("a quest");
    let quest_doc = DocKey::Quest(quest_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    // Edit once to arm the debounce timer, then spawn a snapshot and measure
    // the next edit while the snapshot thread is running and a quest doc is
    // open (its environment holds a weak project reference).
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: "Snapshot Armed".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let mut edit_ms: Vec<f64> = Vec::new();
    for index in 0..5 {
        h.run_timers_after(Duration::from_millis(3100));
        let started = Instant::now();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: item_doc.clone(),
            path: FieldPath::new("name"),
            value: format!("Edit During Snapshot {index}"),
            coalesce: false,
        }));
        edit_ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let edit_max = edit_ms.iter().copied().fold(0.0, f64::max);
    eprintln!("perf edit during recovery snapshot: {edit_ms:?} max {edit_max:.3} ms");
    perf_budget("edit during recovery snapshot", edit_max, 16.0, true);

    // One keystroke in the open quest editor.
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    let _ = h.render();
    let base_text = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == quest_doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.current.clone())
        .expect("quest source");
    let mut quest_ms: Vec<f64> = Vec::new();
    for index in 0..5 {
        let started = Instant::now();
        h.send(Msg::Quest(crate::msg::QuestMsg::TextChanged {
            doc: quest_doc.clone(),
            text: format!("{base_text}\n// keystroke {index}\n"),
        }));
        quest_ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let quest_max = quest_ms.iter().copied().fold(0.0, f64::max);
    eprintln!("perf quest keystroke: {quest_ms:?} max {quest_max:.3} ms");
    perf_budget("quest keystroke", quest_max, 8.0, true);
    drop(hooks);
    drop(temp);
}

#[test]
fn recovery_restores_paint_layers_as_unsaved_edits_and_save_writes_them() {
    let Some((mut h, temp, hooks, _project)) = g1_import_project("r3-paint-recovery") else {
        eprintln!(
            "skipping recovery_restores_paint_layers_as_unsaved_edits_and_save_writes_them: test data is missing"
        );
        return;
    };
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let key = DocKey::GfxPaint {
        file: "gfx021".to_owned(),
        id: 7,
    };
    h.send(Msg::Document(DocumentMsg::Open(key.clone())));
    let _ = h.render();
    let _ = h.render();
    let (frame_resource, frame_slice) = {
        let index = doc_index(&h, &key);
        let frame = &h.app().documents[index]
            .paint
            .as_ref()
            .expect("paint")
            .frames[0];
        (frame.resource, frame.slice)
    };
    let layer_key =
        eostudio_core::gfx_layers::GfxLayerKey::new("gfx021", 7, frame_resource, frame_slice);
    h.send(Msg::Paint(crate::msg::PaintMsg::LayerAction {
        doc: key.clone(),
        action: crate::msg::PaintLayerAction::Add,
    }));
    let _ = h.render();
    let local = {
        let index = doc_index(&h, &key);
        h.app().documents[index]
            .paint
            .as_ref()
            .expect("paint")
            .canvas_point_for_pixel(2, 2)
    };
    let mouse = |kind: bevel::MouseKind| bevel::MouseEvent {
        kind,
        position: local,
        buttons: bevel::MouseButtons {
            left: true,
            ..bevel::MouseButtons::default()
        },
        modifiers: Modifiers::NONE,
        clicks: 1,
    };
    h.send(Msg::Paint(crate::msg::PaintMsg::Mouse {
        doc: key.clone(),
        event: mouse(bevel::MouseKind::Down(MouseButton::Left)),
    }));
    h.send(Msg::Paint(crate::msg::PaintMsg::Mouse {
        doc: key.clone(),
        event: mouse(bevel::MouseKind::Up(MouseButton::Left)),
    }));
    let _ = h.render();
    assert_eq!(
        h.app().documents[doc_index(&h, &key)]
            .paint
            .as_ref()
            .expect("paint")
            .layers
            .len(),
        2
    );
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    let session = crate::recovery::session_dirs_for_test(&project_dir)
        .into_iter()
        .next()
        .expect("session dir");
    let state = newest_state_text(&session);
    let toml_rel = eostudio_core::gfx_layers::layer_toml_path(&layer_key);
    let png_rel = eostudio_core::gfx_layers::layer_png_path(&layer_key, 1);
    assert!(
        state.contains(&toml_rel),
        "snapshot misses {toml_rel}: {state}"
    );
    assert!(
        state.contains(&png_rel),
        "snapshot misses {png_rel}: {state}"
    );
    assert!(
        state.contains(&format!("gfx/gfx021/{frame_resource}.png")),
        "snapshot misses the flattened bitmap: {state}"
    );
    crash(&mut h);
    drop(h);
    drop(hooks);

    let (mut h2, hooks2) = reopen(&config, &project_dir);
    let _ = h2.render();
    assert!(h2.app().recovery_has_offer());
    h2.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h2.render();
    wait_until(&mut h2, "paint layers restored", |app| {
        !app.recovery_has_offer()
            && app.open.as_ref().is_some_and(|open| {
                open.project
                    .gfx_frame_layers(&layer_key)
                    .is_some_and(|frame| {
                        frame.layers.len() == 2
                            && frame.layers[1].name == "Layer 1"
                            && frame.layers[1].image.pixels
                                [((2 * frame.rect.width + 2) * 4) as usize..][..4]
                                == [255, 0, 0, 255]
                    })
            })
    });
    // Nothing is written until Save.
    let disk_toml = project_dir.join(&toml_rel);
    let disk_png = project_dir.join(&png_rel);
    assert!(!disk_toml.exists());
    assert!(!disk_png.exists());
    h2.send(Msg::Menu(MenuMsg::Save));
    let _ = h2.render();
    assert!(disk_toml.exists());
    assert!(disk_png.exists());
    let root = project_dir.to_string_lossy().into_owned();
    let saved = Project::load(&NativeFs, &root).expect("reload saved");
    assert_eq!(
        saved
            .gfx_frame_layers(&layer_key)
            .map(|frame| frame.layers.len()),
        Some(2)
    );
    drop(hooks2);
}

#[test]
fn r2_fix_interrupted_auto_open_still_offers_recovery_when_opened_manually() {
    let (mut h, _temp, config, project_dir, hooks) = open_fixture("r2-fix-recovery-marker");
    open_item(&mut h, "Recovered Sword");
    crate::recovery::snapshot_now_for_test(h.app()).expect("snapshot");
    crash(&mut h);
    drop(h);
    drop(hooks);

    let hooks2 = TestHooks::set(Some(config.clone()), None);
    let mut settings = Settings::load();
    settings.recent_projects = vec![project_dir.to_string_lossy().into_owned()];
    settings.reopen_last_project = true;
    settings.auto_open_in_progress = true;
    settings.save().expect("seed settings");
    let mut h2 = Harness::<App>::new(1024, 768).expect("GPU adapter");
    let _ = h2.render();
    assert!(
        h2.app().open.is_none(),
        "interrupted marker stops auto-open"
    );
    assert!(h2.app().welcome_panel.is_some());
    assert!(
        !h2.app().recovery_has_offer(),
        "no recovery offer before the project is open"
    );

    h2.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    wait_until(&mut h2, "manual project open", |app| app.open.is_some());
    let _ = h2.render();
    assert!(
        h2.app().recovery_has_offer(),
        "recovery's offer still appears when the user opens the project"
    );
    assert!(dialog_button(&mut h2, "Restore").is_some());
    drop(hooks2);
}
