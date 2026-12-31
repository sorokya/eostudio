use super::harness::*;

use crate::external_open::{OpenPlatform, OpenTarget, can_open_file, open_command};
use crate::msg::{DocumentMsg, EditorMsg, HelpMsg, MenuMsg, Msg, ProblemsMsg, TreeMsg, WatchMsg};
use eostudio_core::project::{MANIFEST_FILE, blank_record};
use eostudio_core::validate;

fn key(name: &str) -> Key {
    Key::new(name).expect("valid key")
}

fn write_project(dir: &Path, items: &[(&str, &str)]) {
    let mut project = Project::from_preset("0.3.x", "Broken File Project").expect("preset");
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
    project.mark_lock_dirty();
    project
        .save(&NativeFs, &dir.to_string_lossy())
        .expect("save");
}

fn wait_until(h: &mut Harness<App>, label: &str, mut check: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !check(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(40));
    }
}

fn open_fixture(
    label: &str,
    items: &[(&str, &str)],
) -> (Harness<App>, TempDir, PathBuf, TestHooks) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    fs::create_dir_all(&project_dir).expect("project dir");
    write_project(&project_dir, items);
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "project open", |app| app.open.is_some());
    h.paint();
    (h, temp, project_dir, hooks)
}

fn label_texts(h: &mut Harness<App>) -> Vec<String> {
    h.widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect()
}

fn dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

#[test]
fn broken_record_loads_shows_in_problems_and_tree_and_cannot_be_edited_or_saved() {
    let (h, temp, project_dir, hooks) = open_fixture(
        "r2-broken-load",
        &[("good", "Good Sword"), ("bad", "Bad Sword")],
    );
    let bad_path = project_dir.join("items/bad.toml");
    let bad_bytes = b"name = \"unterminated\n[broken\n";
    fs::write(&bad_path, bad_bytes).expect("write broken record");
    // Reopen with the broken file on disk.
    drop(h);
    drop(hooks);
    let config = temp.path.join("config");
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "project open with broken file", |app| {
        app.open.is_some()
    });
    h.paint();
    let open = h.app().open.as_ref().expect("project opened");
    assert!(open.project.tables["items"].contains_key(&key("good")));
    assert!(!open.project.tables["items"].contains_key(&key("bad")));
    assert!(open.project.broken_file("items/bad.toml").is_some());

    // Problems shows the broken file with its display name, line and reason.
    let problems = h.app().problem_state.view.clone();
    let broken_row = problems
        .iter()
        .find(|row| row.problem.code == validate::BROKEN_FILE)
        .unwrap_or_else(|| panic!("broken-file problem missing: {problems:?}"));
    assert!(
        broken_row.location.contains("Line"),
        "problem location shows the line: {:?}",
        broken_row.location
    );
    assert!(
        !broken_row.location.contains("items/bad.toml"),
        "{:?}",
        broken_row.location
    );
    assert!(
        broken_row
            .message
            .to_lowercase()
            .contains("couldn't be read"),
        "{:?}",
        broken_row.message
    );

    // The tree shows a broken row, and activating it does not open an editor.
    let tree_handle = h.app().project_tree;
    let broken_node = h.ui()[tree_handle].find("broken:items/bad.toml");
    let node = if let Some(node) = broken_node {
        node
    } else {
        let root = h.ui()[tree_handle]
            .find("table:items")
            .expect("items section");
        h.send(Msg::Tree(TreeMsg::Expand(root)));
        h.paint();
        h.ui()[tree_handle]
            .find("broken:items/bad.toml")
            .expect("broken tree row")
    };
    assert_eq!(
        h.ui()[tree_handle].caption(node),
        Some("Bad (can't be read)")
    );
    let good_node = h.ui()[tree_handle]
        .find("record:items:good")
        .expect("good sibling row");
    let broken_image = h.ui()[tree_handle]
        .node_image(node)
        .expect("broken row icon");
    let good_image = h.ui()[tree_handle]
        .node_image(good_node)
        .expect("good row icon");
    assert_ne!(
        broken_image, good_image,
        "broken items use an error mark instead of the normal icon"
    );
    h.send(Msg::Tree(TreeMsg::Activate(node)));
    h.paint();
    assert!(
        !h.app().documents.iter().any(
            |document| matches!(&document.key, DocKey::Record { key, .. } if key.as_str() == "bad")
        ),
        "broken record does not open an editor"
    );
    let status = h.app().status;
    let text = h.ui()[status].text(0).unwrap_or_default().to_owned();
    assert!(
        text.contains("can't be read") || text.contains("couldn't be read"),
        "{text}"
    );

    // Editing and saving another record never writes or deletes the broken file.
    let good_doc = DocKey::Record {
        table: "items".to_owned(),
        key: key("good"),
    };
    h.send(Msg::Document(DocumentMsg::Open(good_doc.clone())));
    h.paint();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: good_doc,
        path: FieldPath::new("name"),
        value: "Changed Good Sword".to_owned(),
        coalesce: false,
    }));
    h.paint();
    h.send(Msg::Menu(MenuMsg::Save));
    h.paint();
    wait_until(&mut h, "save finishes", |app| {
        app.open
            .as_ref()
            .is_some_and(|open| !open.project.is_dirty())
    });
    assert_eq!(
        fs::read(&bad_path).expect("broken file still there"),
        bad_bytes
    );
    let good = fs::read_to_string(project_dir.join("items/good.toml")).unwrap();
    assert!(good.contains("Changed Good Sword"), "{good}");
    drop(hooks);
    drop(temp);
}

#[test]
fn broken_record_fixed_outside_reloads_by_itself() {
    let (h, temp, project_dir, hooks) = open_fixture(
        "r2-broken-fix",
        &[("good", "Good Sword"), ("bad", "Bad Sword")],
    );
    drop(h);
    // Write a valid record first, keep its bytes as the fixed content.
    let bad_path = project_dir.join("items/bad.toml");
    let bad_bytes = fs::read(&bad_path).expect("valid record bytes");
    fs::write(&bad_path, b"name = \"unterminated\n").expect("break record");
    let config = temp.path.join("config");
    let hooks2 = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open broken", |app| app.open.is_some());
    h.paint();
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .broken_file("items/bad.toml")
            .is_some()
    );
    fs::write(&bad_path, &bad_bytes).expect("fix record outside");
    h.send(Msg::Watch(WatchMsg::Changed {
        paths: vec!["items/bad.toml".to_owned()],
    }));
    h.paint();
    wait_until(&mut h, "fixed record reloads", |app| {
        app.open.as_ref().is_some_and(|open| {
            open.project.tables["items"].contains_key(&key("bad"))
                && open.project.broken_file("items/bad.toml").is_none()
        })
    });
    h.run_timers_after(Duration::from_millis(400));
    // Problems are computed in the background; wait for the new list.
    wait_until(
        &mut h,
        "the broken-file problem disappears after fixing",
        |app| {
            app.problem_state
                .view
                .iter()
                .all(|row| row.problem.code != validate::BROKEN_FILE)
        },
    );
    drop(hooks2);
    drop(hooks);
    drop(temp);
}

#[test]
fn merge_conflict_record_says_merge_conflict_and_leads_to_git_panel() {
    let (h, temp, project_dir, hooks) = open_fixture(
        "r2-merge-conflict",
        &[("good", "Good Sword"), ("bad", "Bad Sword")],
    );
    drop(h);
    let bad_path = project_dir.join("items/bad.toml");
    let conflicted = "<<<<<<< HEAD\nname = \"Ours\"\n=======\nname = \"Theirs\"\n>>>>>>> branch\n";
    fs::write(&bad_path, conflicted).expect("write conflicted record");
    let config = temp.path.join("config");
    let hooks2 = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open with merge conflict", |app| app.open.is_some());
    h.paint();
    let broken = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .broken_file("items/bad.toml")
        .expect("broken listed");
    assert!(broken.merge_conflict);
    assert_eq!(broken.reason(), "has a merge conflict");
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.problem.code == validate::MERGE_CONFLICT)
        .expect("merge-conflict problem");
    assert!(
        h.app().problem_state.view[row]
            .message
            .contains("merge conflict"),
        "{:?}",
        h.app().problem_state.view[row].message
    );
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    h.paint();
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].is_panel_closed(crate::shell::dock::GIT_ID),
        Some(false),
        "activating the conflict problem shows the Git panel"
    );
    let status = h.app().status;
    let text = h.ui()[status].text(0).unwrap_or_default().to_owned();
    assert!(text.contains("merge conflict"), "{text}");
    drop(hooks2);
    drop(hooks);
    drop(temp);
}

#[test]
fn build_is_refused_for_broken_record_and_names_the_file() {
    let (h, temp, project_dir, hooks) = open_fixture(
        "r2-broken-build",
        &[("good", "Good Sword"), ("bad", "Bad Sword")],
    );
    drop(h);
    let bad_path = project_dir.join("items/bad.toml");
    fs::write(&bad_path, b"not toml = =").expect("break record");
    let config = temp.path.join("config");
    let hooks2 = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open", |app| app.open.is_some());
    h.paint();
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    h.paint();
    assert!(
        h.app().build_state.active_token.is_none(),
        "a broken record blocks the build before it starts"
    );
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("Can't build")
            && output.contains("Bad")
            && output.contains("can't be read"),
        "{output}"
    );
    assert!(
        h.find::<Button<Msg>>("OK").is_some(),
        "reason dialog is shown"
    );
    drop(hooks2);
    drop(hooks);
    drop(temp);
}

#[test]
fn broken_manifest_and_schema_open_error_dialog_shows_file_line_reason_and_actions() {
    // Broken eostudio.toml.
    let temp = TempDir::new("r2-open-error-manifest");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_project(&project_dir, &[("good", "Good Sword")]);
    fs::write(
        project_dir.join(MANIFEST_FILE),
        "format_version = 2\nname = \n",
    )
    .expect("break manifest");
    let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "open error dialog", |app| {
        app.open_error_form.is_some()
    });
    h.paint();
    let labels = label_texts(&mut h).join("\n");
    assert!(
        labels.contains("File:") && labels.contains("eostudio.toml"),
        "{labels}"
    );
    assert!(labels.contains("Line:"), "{labels}");
    assert!(labels.contains("Reason:"), "{labels}");
    assert!(dialog_button(&mut h, "Open File").is_some());
    assert!(dialog_button(&mut h, "Open Folder").is_some());
    let ok_button = dialog_button(&mut h, "OK").expect("OK");
    let form = h.app().open_error_form.expect("dialog form");
    let form_rect = h.form_rect(form).expect("dialog rect");
    let ok_rect = h.widget_rect(ok_button).expect("OK rect");
    assert!(
        ok_rect.bottom() <= form_rect.bottom() - 8,
        "dialog buttons keep a bottom margin: {ok_rect:?} inside {form_rect:?}"
    );
    // Keyboard: Tab reaches Open File and Enter invokes it without closing the dialog.
    h.press_key(InputKey::Tab, Modifiers::NONE);
    h.paint();
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.paint();
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("Open file:") || output.contains("Open folder:"),
        "keyboard action ran: {output}"
    );
    // OK closes the dialog.
    let ok = dialog_button(&mut h, "OK").expect("OK");
    h.click_widget(ok);
    h.paint();
    assert!(h.app().open_error_form.is_none());
    drop(hooks);

    // Broken schema.
    let temp = TempDir::new("r2-open-error-schema");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config");
    fs::create_dir_all(&project_dir).expect("project");
    write_project(&project_dir, &[("good", "Good Sword")]);
    fs::write(
        project_dir.join("schema/items.toml"),
        "table = \"items\"\nfields = [\n",
    )
    .expect("break schema");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_until(&mut h, "schema open error dialog", |app| {
        app.open_error_form.is_some()
    });
    h.paint();
    let labels = label_texts(&mut h).join("\n");
    assert!(
        labels.contains("File:") && labels.contains("items.toml"),
        "{labels}"
    );
    assert!(labels.contains("Reason:"), "{labels}");
    assert!(dialog_button(&mut h, "Open File").is_some());
    assert!(dialog_button(&mut h, "Open Folder").is_some());
    // Escape closes.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
    assert!(h.app().open_error_form.is_none());
    drop(hooks);
    drop(temp);
}

#[test]
#[ignore = "r2-recovery review screenshots (writes PNGs to target/review; run with --ignored)"]
fn r2_recovery_review_screenshots() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        // Broken file project: Problems and tree.
        let temp = TempDir::new(&format!("r2-recovery-shots-{width}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("config");
        fs::create_dir_all(&project_dir).expect("project");
        write_project(
            &project_dir,
            &[("good", "Good Sword"), ("bad", "Bad Sword")],
        );
        fs::write(
            project_dir.join("items/bad.toml"),
            "<<<<<<< HEAD\nname = \"Ours\"\n=======\nname = \"Theirs\"\n>>>>>>> other\n",
        )
        .expect("write conflict");
        let hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("GPU adapter");
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        wait_until(&mut h, "open", |app| app.open.is_some());
        h.paint();
        let tree = h.app().project_tree;
        if let Some(root) = h.ui()[tree].find("table:items") {
            h.send(Msg::Tree(TreeMsg::Expand(root)));
        }
        h.paint();
        save_app_screenshot(&mut h, &format!("r2-recovery-broken-{width}x{height}.png"));
        drop(h);
        drop(hooks);

        // Open error dialog.
        let temp2 = TempDir::new(&format!("r2-recovery-open-error-{width}"));
        let config2 = temp2.path.join("config");
        let bad_project = temp2.path.join("project");
        fs::create_dir_all(&config2).expect("config");
        fs::create_dir_all(&bad_project).expect("project");
        write_project(&bad_project, &[("good", "Good Sword")]);
        fs::write(
            bad_project.join(MANIFEST_FILE),
            "format_version = 2\nname = \n",
        )
        .expect("break manifest");
        let hooks2 = TestHooks::set(Some(config2), Some(bad_project));
        let mut h2 = Harness::<App>::new(width, height).expect("GPU adapter");
        let form = h2.app().form;
        {
            let __r = h2.ui().form_rect(form).unwrap_or_default();
            h2.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        wait_until(&mut h2, "open error", |app| app.open_error_form.is_some());
        h2.paint();
        save_app_screenshot(
            &mut h2,
            &format!("r2-recovery-open-error-{width}x{height}.png"),
        );
        drop(h2);
        drop(hooks2);

        // Restore dialog: make a recovery snapshot then simulate a crash.
        let temp3 = TempDir::new(&format!("r2-recovery-restore-shot-{width}"));
        let config3 = temp3.path.join("config");
        let project3 = temp3.path.join("project");
        fs::create_dir_all(&config3).expect("config");
        fs::create_dir_all(&project3).expect("project");
        write_project(&project3, &[("good", "Good Sword")]);
        let hooks3 = TestHooks::set(Some(config3.clone()), Some(project3.clone()));
        let mut h3 = Harness::<App>::new(width, height).expect("GPU adapter");
        let form = h3.app().form;
        {
            let __r = h3.ui().form_rect(form).unwrap_or_default();
            h3.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        wait_until(&mut h3, "open", |app| app.open.is_some());
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: key("good"),
        };
        h3.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h3.paint();
        h3.send(Msg::Editor(EditorMsg::Str {
            doc,
            path: FieldPath::new("name"),
            value: "Unsaved Good Sword".to_owned(),
            coalesce: false,
        }));
        h3.paint();
        crate::recovery::snapshot_now_for_test(h3.app()).expect("snapshot");
        h3.send(Msg::Recovery(crate::msg::RecoveryMsg::CrashForTest));
        h3.paint();
        drop(h3);
        drop(hooks3);
        let hooks4 = TestHooks::set(Some(config3), Some(project3));
        let mut h4 = Harness::<App>::new(width, height).expect("GPU adapter");
        let form = h4.app().form;
        {
            let __r = h4.ui().form_rect(form).unwrap_or_default();
            h4.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        wait_until(&mut h4, "open restore offer", |app| app.open.is_some());
        h4.paint();
        // The project_opened dialog is shown synchronously after open.
        let _ = h4.wait_for_message(Duration::from_millis(50));
        h4.paint();
        save_app_screenshot(
            &mut h4,
            &format!("r2-recovery-restore-dialog-{width}x{height}.png"),
        );
        drop(h4);
        drop(hooks4);
        drop(temp3);
        drop(temp2);
        drop(temp);
    }
}

#[test]
fn external_open_commands_are_safe_and_limited_to_project_data_types() {
    assert!(can_open_file("items/sword.toml"));
    assert!(can_open_file("ids.lock.toml"));
    assert!(can_open_file("quests/intro.oqf"));
    assert!(can_open_file("quests/intro.eqf"));
    assert!(can_open_file("gfx/gfx023/1.png"));
    assert!(can_open_file("client/help/index.txt"));
    assert!(can_open_file("client/strings/dat001.toml"));
    assert!(!can_open_file("gfx/gfx023/evil.bat"));
    assert!(!can_open_file("client/evil.exe"));
    assert!(!can_open_file("items/evil.cmd"));
    assert!(!can_open_file("no_extension"));
    assert!(!can_open_file("../outside.txt"));
    assert!(!can_open_file("../outside.toml"));
    assert!(!can_open_file("client/../../outside.txt"));
    assert!(!can_open_file("items/../outside.png"));

    let (program, args) = open_command(
        "C:/Projects/p/a&calc.toml",
        OpenTarget::File,
        OpenPlatform::Windows,
    );
    assert_eq!(program, "explorer.exe");
    assert_eq!(args, vec!["C:\\Projects\\p\\a&calc.toml"]);
    assert!(!program.contains("cmd"));

    let (program, args) = open_command(
        "C:/Projects/p/My Folder",
        OpenTarget::Folder,
        OpenPlatform::Windows,
    );
    assert_eq!(program, "explorer.exe");
    assert_eq!(args, vec!["C:\\Projects\\p\\My Folder"]);

    let (program, args) = open_command("a&b.toml", OpenTarget::File, OpenPlatform::Linux);
    assert_eq!(program, "xdg-open");
    assert_eq!(args, vec!["a&b.toml"]);
    let (program, args) = open_command("a&b.toml", OpenTarget::File, OpenPlatform::MacOs);
    assert_eq!(program, "open");
    assert_eq!(args, vec!["a&b.toml"]);
}

#[test]
fn open_file_falls_back_to_folder_for_unexpected_project_files() {
    let (mut h, temp, project_dir, hooks) =
        open_fixture("r2-open-fallback", &[("good", "Good Sword")]);
    let bat = project_dir.join("gfx/gfx023/evil.bat");
    fs::create_dir_all(bat.parent().unwrap()).expect("gfx dir");
    fs::write(&bat, b"@echo off\n").expect("evil bat");
    h.paint();
    h.send(Msg::Help(HelpMsg::OpenExternalFile(
        bat.to_string_lossy().into_owned(),
    )));
    h.paint();
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("Open folder:") && !output.contains("Open file:"),
        "unexpected file types only open their folder: {output}"
    );
    drop(hooks);
    drop(temp);
}
