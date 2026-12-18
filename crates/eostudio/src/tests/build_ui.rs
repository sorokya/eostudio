use super::harness::*;

use bevel::{Button, ComboBox, Edit, ModalResult};
use eostudio_core::project::{Manifest, NativeFs, TargetFormat, create_project_files};

use crate::dialogs::messages::{LossLink, WorkMsg};
use crate::documents::DocKey;
use crate::loss_doc::{LossRowData, resolve_loss_link};
use crate::msg::{MenuMsg, Msg};

fn wait_for_open(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
}

fn wait_until(h: &mut Harness<App>, label: &str, mut done: impl FnMut(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !done(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn set_edit_text(h: &mut Harness<App>, handle: Handle<Edit<Msg>>, text: &str) {
    h.ui()[handle].set_text(text);
}

fn set_combo(h: &mut Harness<App>, handle: Handle<ComboBox<Msg>>, row: usize) {
    h.ui()[handle].select(Some(row));
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("create copy dir");
    for entry in fs::read_dir(src).expect("read source dir") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            fs::copy(&path, &target).expect("copy test data file");
        }
    }
}

fn dialog_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn wait_for_visible_button(h: &mut Harness<App>, caption: &str) -> Handle<Button<Msg>> {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if let Some(button) = dialog_button(h, caption) {
            return button;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for button `{caption}`"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn new_empty_project(temp: &TempDir, label: &str) -> PathBuf {
    new_empty_project_preset(temp, label, "0.3.x")
}

fn new_empty_project_preset(temp: &TempDir, label: &str, preset: &str) -> PathBuf {
    let root = temp.path.join(label);
    let manifest = Manifest::new("Empty Project", preset);
    let root_text = root.to_string_lossy().into_owned();
    create_project_files(&NativeFs, &root_text, &manifest).expect("create empty project");
    root
}

/// Imports into the already-open project through the dialog (the target
/// folder field is hidden). Returns the client item key captured before the
/// import when `capture` is given.
fn import_into_open_dialog(
    h: &mut Harness<App>,
    format_index: usize,
    source: &Path,
    preset_index: usize,
    overwrite: bool,
    screenshot: Option<&str>,
) {
    h.send(Msg::Menu(MenuMsg::ImportProject(format_index)));
    let _ = h.render();
    let (
        project_open,
        format,
        policy,
        source_edit,
        target_edit,
        preset_combo,
        skip_radio,
        overwrite_radio,
        ok,
    ) = {
        let dialog = h.app().import_dialog.as_ref().expect("Import dialog opens");
        (
            dialog.project_open,
            dialog.format_index,
            dialog.conflict_policy,
            dialog.source_edit,
            dialog.target_edit,
            dialog.preset_combo,
            dialog.skip_radio,
            dialog.overwrite_radio,
            dialog.ok,
        )
    };
    assert!(project_open, "project is open");
    assert_eq!(format, format_index);
    assert!(
        !h.ui()[target_edit].is_visible(),
        "target folder field is hidden when a project is open"
    );
    assert_eq!(
        policy,
        eostudio_formats::ConflictPolicy::Skip,
        "conflict choice defaults to Skip"
    );
    set_edit_text(h, source_edit, &source.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportSource(
        source.to_string_lossy().into_owned(),
    )));
    set_combo(h, preset_combo, preset_index);
    h.send(Msg::Work(WorkMsg::ImportPreset(preset_index)));
    let radio = if overwrite {
        overwrite_radio
    } else {
        skip_radio
    };
    h.click_widget(radio);
    let _ = h.render();
    assert_eq!(
        h.app().import_dialog.as_ref().unwrap().conflict_policy,
        if overwrite {
            eostudio_formats::ConflictPolicy::Overwrite
        } else {
            eostudio_formats::ConflictPolicy::Skip
        }
    );
    if let Some(name) = screenshot {
        save_app_screenshot(h, name);
    }
    h.click_widget(ok);
    wait_until(h, "open-project import to finish", |app| {
        app.import_dialog.is_none() && app.build_state.active_token.is_none() && app.open.is_some()
    });
    let _ = h.render();
}

fn copy_client_sources(client_dir: &Path, dest: &Path) {
    for sub in ["pub", "data", "help"] {
        let from = client_dir.join(sub);
        if from.is_dir() {
            copy_dir(&from, &dest.join(sub));
        }
    }
}

fn open_loss_doc(h: &Harness<App>) -> &crate::loss_doc::LossDoc {
    h.app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::LossReport)
        .and_then(|document| document.loss.as_ref())
        .expect("Loss report tab is open")
}

fn export_via_dialog(
    h: &mut Harness<App>,
    format_index: usize,
    out_dir: &Path,
    screenshot: Option<&str>,
) {
    h.send(Msg::Menu(MenuMsg::ExportProject(format_index)));
    let _ = h.render();
    let (output_edit, ok) = {
        let dialog = h.app().export_dialog.as_ref().expect("Export dialog opens");
        assert_eq!(dialog.format_index, format_index);
        (dialog.output_edit, dialog.ok)
    };
    set_edit_text(h, output_edit, &out_dir.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ExportOutput(
        out_dir.to_string_lossy().into_owned(),
    )));
    h.ui()[output_edit].select(0, 0);
    let _ = h.render();
    if let Some(name) = screenshot {
        save_app_screenshot(h, name);
    }
    h.click_widget(ok);
    // Validation errors in the test data prompt; click Yes to build anyway. If
    // the project validates cleanly the export finishes without a prompt.
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if let Some(yes) = dialog_button(h, "Build Anyway") {
            h.click_widget(yes);
            let _ = h.render();
            break;
        }
        if h.app().export_dialog.is_none() {
            break;
        }
        assert!(Instant::now() < deadline, "export did not prompt or finish");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    wait_until(h, "export to finish", |app| {
        app.export_dialog.is_none()
            && app.build_state.active_token.is_none()
            && app
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport)
    });
    let _ = h.render();
}

fn import_via_dialog(
    h: &mut Harness<App>,
    format_index: usize,
    source: &Path,
    target: &Path,
    preset_index: usize,
    screenshot: Option<&str>,
) {
    h.send(Msg::Menu(MenuMsg::ImportProject(format_index)));
    let _ = h.render();
    let (source_edit, target_edit, preset_combo, ok) = {
        let dialog = h.app().import_dialog.as_ref().expect("Import dialog opens");
        assert_eq!(dialog.format_index, format_index);
        (
            dialog.source_edit,
            dialog.target_edit,
            dialog.preset_combo,
            dialog.ok,
        )
    };
    set_edit_text(h, source_edit, &source.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportSource(
        source.to_string_lossy().into_owned(),
    )));
    set_edit_text(h, target_edit, &target.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportTarget(
        target.to_string_lossy().into_owned(),
    )));
    set_combo(h, preset_combo, preset_index);
    h.send(Msg::Work(WorkMsg::ImportPreset(preset_index)));
    let _ = h.render();
    if let Some(name) = screenshot {
        save_app_screenshot(h, name);
    }
    h.click_widget(ok);
    wait_until(h, "import to finish", |app| {
        app.import_dialog.is_none() && app.open.as_ref().is_some_and(|open| open.path == target)
    });
    let _ = h.render();
}

#[test]
fn m11_b_new_project_dialog_end_to_end() {
    let temp = TempDir::new("m11-b-new-project");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let project_dir = temp.path.join("harbor_world");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();
    assert!(h.app().welcome_panel.is_some());
    let new_button =
        dialog_button(&mut h, "New Project\u{2026}").expect("welcome New Project button");
    let import_button = dialog_button(&mut h, "Import\u{2026}").expect("welcome Import button");
    assert!(
        h.ui()[new_button].is_enabled(),
        "welcome New Project enabled"
    );
    assert!(h.ui()[import_button].is_enabled(), "welcome Import enabled");
    save_app_screenshot(&mut h, "m11-b-welcome.png");

    h.send(Msg::Menu(MenuMsg::NewProject));
    let _ = h.render();
    assert!(
        h.app().new_project_dialog.is_some(),
        "New Project dialog opens"
    );
    let (folder_edit, name_edit, preset_combo, git_check) = {
        let dialog = h.app().new_project_dialog.as_ref().unwrap();
        (
            dialog.folder_edit,
            dialog.name_edit,
            dialog.preset_combo,
            dialog.git_check,
        )
    };
    set_edit_text(&mut h, folder_edit, &project_dir.to_string_lossy());
    h.send(Msg::Work(WorkMsg::NewProjectFolder(
        project_dir.to_string_lossy().into_owned(),
    )));
    set_edit_text(&mut h, name_edit, "Harbor World");
    h.send(Msg::Work(WorkMsg::NewProjectName(
        "Harbor World".to_owned(),
    )));
    set_combo(&mut h, preset_combo, 1);
    h.send(Msg::Work(WorkMsg::NewProjectPreset(1)));
    h.send(Msg::Work(WorkMsg::NewProjectGitInit(true)));
    let _ = h.render();
    let create_enabled = {
        let ok = h.app().new_project_dialog.as_ref().unwrap().ok;
        h.ui()[ok].is_enabled()
    };
    assert!(create_enabled, "valid new project enables Create");
    save_app_screenshot(&mut h, "m11-b-new-project.png");

    let ok = h.app().new_project_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    wait_for_open(&mut h);
    let _ = h.render();
    assert!(h.app().new_project_dialog.is_none());

    let open = h.app().open.as_ref().expect("new project opened");
    assert_eq!(open.project.manifest.name, "Harbor World");
    assert_eq!(open.project.manifest.preset, "0.0.28");
    assert_eq!(open.path, project_dir);
    let manifest = fs::read_to_string(project_dir.join("eostudio.toml")).expect("manifest written");
    assert!(manifest.contains("name = \"Harbor World\""));
    assert!(manifest.contains("preset = \"0.0.28\""));
    let attributes = fs::read_to_string(project_dir.join(".gitattributes")).expect("gitattributes");
    assert!(attributes.contains("ids.lock.toml merge=eostudio-ids"));
    assert!(attributes.contains("gfx/**/*.png filter=lfs diff=lfs merge=lfs -text"));
    assert!(project_dir.join(".gitignore").is_file());
    assert!(project_dir.join("schema/items.toml").is_file());
    assert!(project_dir.join("formulas.toml").is_file());
    for target in ["client", "vanilla", "eoserv", "deep"] {
        assert!(
            manifest.contains(&format!("[targets.{target}]")),
            "new project has default target {target}: {manifest}"
        );
        assert!(open.project.manifest.targets.contains_key(target));
    }
    if !crate::dialogs::new_project::git_lfs_available() {
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.contains("Git LFS is not installed")),
            "missing git-lfs logs a plain warning"
        );
    }
    if crate::dialogs::new_project::git_available() {
        let output = std::process::Command::new("git")
            .args(["config", "--local", "--get", "merge.eostudio-ids.driver"])
            .current_dir(&project_dir)
            .output()
            .expect("git config");
        let driver = String::from_utf8_lossy(&output.stdout);
        assert!(
            driver.contains("merge-ids"),
            "merge driver configured: {driver}"
        );
        assert!(project_dir.join(".git").is_dir());
    }
    assert_eq!(
        h.app().settings.default_projects_folder,
        temp.path.to_string_lossy()
    );
    let _ = git_check;
}

#[test]
fn m11_b_import_dialog_vanilla_detect_and_failure_offset() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_b_import_dialog_vanilla_detect: test data is missing");
        return;
    };
    let temp = TempDir::new("m11-b-import-vanilla");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let source_copy = temp.path.join("server_copy");
    copy_dir(&server, &source_copy);
    let target = temp.path.join("imported");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::ImportProject(0)));
    let _ = h.render();
    assert!(h.app().import_dialog.is_some(), "Import dialog opens");
    let (source_edit, target_edit, preset_combo, ok) = {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        (
            dialog.source_edit,
            dialog.target_edit,
            dialog.preset_combo,
            dialog.ok,
        )
    };
    set_edit_text(&mut h, source_edit, &source_copy.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportSource(
        source_copy.to_string_lossy().into_owned(),
    )));
    set_edit_text(&mut h, target_edit, &target.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportTarget(
        target.to_string_lossy().into_owned(),
    )));
    set_combo(&mut h, preset_combo, 2);
    h.send(Msg::Work(WorkMsg::ImportPreset(2)));
    let _ = h.render();
    save_app_screenshot(&mut h, "m11-b-import.png");
    h.click_widget(ok);
    wait_until(&mut h, "vanilla import to open project", |app| {
        app.import_dialog.is_none() && app.open.is_some()
    });
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.path, target);
        assert!(!open.project.manifest.preset.is_empty());
        assert!(!open.project.tables["items"].is_empty());
        assert!(!open.project.map_documents.is_empty());
    }
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Importing Vanilla server")),
        "progress lines logged to Output"
    );
    let loss = open_loss_doc(&h);
    assert!(loss.content.heading.contains("Import Vanilla server"));
    assert!(loss.content.report.is_empty());
    assert!(!loss.content.notes.is_empty());
    let _ = h.render();

    // Detection failure stays in the dialog and reports the byte offset.
    let bad_source = temp.path.join("bad_source");
    fs::create_dir_all(bad_source.join("pub")).expect("create bad source");
    fs::write(bad_source.join("pub/dat001.eif"), [0u8, 1, 2, 3, 4, 5]).expect("write bad pub");
    let bad_target = temp.path.join("bad_target");
    h.send(Msg::Menu(MenuMsg::ImportProject(0)));
    let _ = h.render();
    let (source_edit, target_edit, preset_combo, ok) = {
        let dialog = h
            .app()
            .import_dialog
            .as_ref()
            .expect("second import dialog");
        (
            dialog.source_edit,
            dialog.target_edit,
            dialog.preset_combo,
            dialog.ok,
        )
    };
    set_edit_text(&mut h, source_edit, &bad_source.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportSource(
        bad_source.to_string_lossy().into_owned(),
    )));
    set_edit_text(&mut h, target_edit, &bad_target.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportTarget(
        bad_target.to_string_lossy().into_owned(),
    )));
    set_combo(&mut h, preset_combo, 2);
    h.send(Msg::Work(WorkMsg::ImportPreset(2)));
    h.click_widget(ok);
    wait_until(&mut h, "detection failure", |app| {
        app.build_state.active_token.is_none()
            && app
                .import_dialog
                .as_ref()
                .is_some_and(|dialog| !dialog.running && !dialog.last_error.is_empty())
    });
    let last_error = h.app().import_dialog.as_ref().unwrap().last_error.clone();
    assert!(
        last_error.contains("offset"),
        "error has offset: {last_error}"
    );
    let status_label = h.app().import_dialog.as_ref().unwrap().status_label;
    let caption = h.ui()[status_label].caption().to_owned();
    assert!(caption.contains("offset"), "dialog shows offset: {caption}");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().import_dialog.is_none(),
        "Esc closes failed import dialog"
    );
}

#[test]
fn m11_b_import_client_dialog_end_to_end() {
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m11_b_import_client_dialog_end_to_end: client data is missing");
        return;
    };
    let temp = TempDir::new("m11-b-import-client");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let source_copy = temp.path.join("client_copy");
    for sub in ["data", "help", "config"] {
        let from = client_dir.join(sub);
        if from.is_dir() {
            copy_dir(&from, &source_copy.join(sub));
        }
    }
    let target = temp.path.join("client_project");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();
    import_via_dialog(&mut h, 1, &source_copy, &target, 1, None);
    let open = h.app().open.as_ref().unwrap();
    assert!(
        open.project
            .client_files
            .keys()
            .any(|path| path.starts_with("strings/") || path.starts_with("help/")),
        "client data imported"
    );
    let loss = open_loss_doc(&h);
    assert!(loss.content.heading.contains("Vanilla client"));
}

#[test]
fn m11_b_export_dialog_loss_tab_links_json_and_eoserv_import() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_b_export_dialog: test data is missing");
        return;
    };
    let temp = TempDir::new("m11-b-export");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out_eoserv");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    let _ = h.render();
    export_via_dialog(&mut h, 2, &out_dir, Some("m11-b-export.png"));
    assert!(
        out_dir.exists()
            && fs::read_dir(&out_dir)
                .expect("read export")
                .next()
                .is_some(),
        "export wrote files"
    );
    let report_total = open_loss_doc(&h).content.report.issues.len();
    assert!(report_total > 0, "EOSERV export has a loss report");
    {
        let list = open_loss_doc(&h).list;
        let report = open_loss_doc(&h).content.report.clone();
        let labels = open_loss_doc(&h).record_labels.clone();
        let action_index = h.ui()[list]
            .columns()
            .iter()
            .position(|column| column.caption() == "Action")
            .expect("Action column is shown");
        let action_width = h.ui()[list].columns()[action_index].get_width();
        let needed = h.ui().text_size("approximated", false).width + 8;
        assert!(
            action_width >= needed,
            "Action column fits 'approximated' by default: {action_width} < {needed}"
        );
        assert!(
            h.ui()[list]
                .columns()
                .iter()
                .all(|column| column.caption() != "Severity"),
            "uniform Loss severity column is hidden"
        );
        let mut checked_drop = false;
        for (index, issue) in report.issues.iter().enumerate() {
            if issue.file == "drops.ini" && issue.code == "drop-rate-normalised" {
                checked_drop = true;
                let label = labels.get(index).expect("record display label");
                assert!(
                    !label.chars().all(|ch| ch.is_ascii_digit()),
                    "drop loss record is not a raw numeric id: {label:?}"
                );
                assert!(
                    !label.contains('(') && !label.contains('_'),
                    "drop loss record shows a plain display name: {label:?}"
                );
            }
        }
        assert!(checked_drop, "the EOSERV export reports drop losses");
    }
    save_app_screenshot(&mut h, "m11-b-loss-report.png");
    {
        let list = open_loss_doc(&h).list;
        let groups = h.ui()[list].group_list().to_vec();
        assert!(!groups.is_empty(), "loss entries use native group headings");
        assert!(
            groups.iter().all(|group| group.title().contains(" (")),
            "group headings carry entry counts: {groups:?}"
        );
    }
    {
        h.send(Msg::Work(WorkMsg::LossSelect(0)));
        let _ = h.render();
        let detail = open_loss_doc(&h).detail_label;
        let caption = h.ui()[detail].caption().to_owned();
        let entry = open_loss_doc(&h)
            .rows
            .iter()
            .find_map(|row| match row {
                LossRowData::Entry { entry } => Some(*entry),
                LossRowData::Group { .. } => None,
            })
            .expect("a loss entry row");
        let issue = open_loss_doc(&h).content.report.issues[entry].clone();
        assert!(
            caption.contains("File:") && caption.contains(&issue.detail),
            "detail pane shows the full detail: {caption}"
        );
    }
    assert!(
        open_loss_doc(&h).content.heading.contains("EOSERV Server"),
        "loss heading uses the plain target name"
    );

    // Sorting and link activation on the loss tab.
    h.send(Msg::Work(WorkMsg::LossSort(2)));
    let _ = h.render();
    assert_eq!(open_loss_doc(&h).sort_column, 2);
    let (row, link) = {
        let app = h.app();
        let project = app.open.as_ref().unwrap().project.as_ref();
        let doc = open_loss_doc(&h);
        let mut found = None;
        for (row, data) in doc.rows.iter().enumerate() {
            if let LossRowData::Entry { entry } = data {
                let issue = &doc.content.report.issues[*entry];
                let link = resolve_loss_link(project, issue);
                if link != LossLink::None {
                    found = Some((row, link));
                    break;
                }
            }
        }
        found.expect("at least one loss entry links to a project item")
    };
    h.send(Msg::Work(WorkMsg::LossActivate(row)));
    let _ = h.render();
    let expected_doc = match link {
        LossLink::Record { table, key } => Some(DocKey::Record {
            table,
            key: Key::new(key).expect("record key"),
        }),
        LossLink::Map { key } => Some(DocKey::Map(Key::new(key).expect("map key"))),
        LossLink::Quest { key, .. } => Some(DocKey::Quest(Key::new(key).expect("quest key"))),
        LossLink::Text { file, .. } => Some(DocKey::Text(file)),
        LossLink::None => None,
    };
    if let Some(expected_doc) = expected_doc {
        assert!(
            h.app().documents.iter().any(|doc| doc.key == expected_doc),
            "loss link opened {expected_doc:?}"
        );
    }

    // Export JSON uses bevel's Save dialog.
    h.send(Msg::Work(WorkMsg::LossExportJson));
    let _ = h.render();
    assert!(h.app().loss_file_dialog.is_some());
    let json_path = temp.path.join("loss-report.json");
    h.send(Msg::Work(WorkMsg::LossFileDialogResult(
        bevel::FileDialogResult::Save {
            path: json_path.to_string_lossy().into_owned(),
            filter: 0,
        },
    )));
    let _ = h.render();
    let json = fs::read_to_string(&json_path).expect("loss JSON written");
    assert!(json.contains("\"issues\""));
    assert_eq!(
        open_loss_doc(&h).exported_json.as_deref(),
        Some(json_path.to_string_lossy().as_ref())
    );

    // Import the exported EOSERV folder into a fresh project (close the open
    // project first so the dialog offers the New project folder field).
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let imported = temp.path.join("imported_eoserv");
    import_via_dialog(&mut h, 2, &out_dir, &imported, 1, None);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.path, imported);
        assert!(!open.project.tables["items"].is_empty());
    }
    assert!(open_loss_doc(&h).content.heading.contains("EOSERV"));
}

#[test]
fn m11_b_export_and_import_deep_dialog_end_to_end() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_b_export_and_import_deep: test data is missing");
        return;
    };
    let temp = TempDir::new("m11-b-deep");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out_deep");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    let _ = h.render();
    export_via_dialog(&mut h, 3, &out_dir, None);
    assert!(
        out_dir.join("pub/serv_shops.epf").is_file(),
        "Deep export writes serv_shops.epf"
    );
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let imported = temp.path.join("imported_deep");
    import_via_dialog(&mut h, 3, &out_dir, &imported, 2, None);
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(open.path, imported);
    assert!(!open.project.tables["shops"].is_empty());
    assert!(open_loss_doc(&h).content.heading.contains("Deep"));
}

fn edit_target_via_dialog(
    h: &mut Harness<App>,
    key: &str,
    output: &str,
    id_policy_index: usize,
    server_schema_index: usize,
) {
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    let _ = h.render();
    assert!(
        h.app().targets_dialog.is_some(),
        "Manage targets dialog opens"
    );
    let (row, output_edit, id_policy_combo, server_schema_combo, ok) = {
        let dialog = h.app().targets_dialog.as_ref().unwrap();
        let row = dialog
            .names
            .iter()
            .position(|name| name == key)
            .unwrap_or_else(|| panic!("target {key} is listed: {:?}", dialog.names));
        (
            row,
            dialog.output_edit,
            dialog.id_policy_combo,
            dialog.server_schema_combo,
            dialog.ok,
        )
    };
    h.send(Msg::Work(WorkMsg::TargetsSelect(row)));
    let _ = h.render();
    set_edit_text(h, output_edit, output);
    h.send(Msg::Work(WorkMsg::TargetsOutput(output.to_owned())));
    set_combo(h, id_policy_combo, id_policy_index);
    h.send(Msg::Work(WorkMsg::TargetsIdPolicy(id_policy_index)));
    set_combo(h, server_schema_combo, server_schema_index);
    h.send(Msg::Work(WorkMsg::TargetsServerSchema(server_schema_index)));
    let _ = h.render();
    let (ok_enabled, validation_caption) = {
        let dialog = h.app().targets_dialog.as_ref().unwrap();
        let ok = dialog.ok;
        let validation = dialog.validation;
        (
            h.ui()[ok].is_enabled(),
            h.ui()[validation].caption().to_owned(),
        )
    };
    assert!(
        ok_enabled,
        "target validation enables OK: {validation_caption}"
    );
    h.click_widget(ok);
    let _ = h.render();
    assert!(h.app().targets_dialog.is_none(), "targets dialog commits");
}

#[test]
fn m11_b_build_dialog_targets_target_menu_override_and_migrations() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_b_build_dialog: test data is missing");
        return;
    };
    let temp = TempDir::new("m11-b-build");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    let _ = h.render();

    // Every new project starts with the four fixed targets; edit the Deep
    // target to compact ids with eo-verity SQLite/MySQL migrations.
    assert_eq!(
        eostudio_core::project::ordered_target_names(
            &h.app().open.as_ref().unwrap().project.manifest.targets
        ),
        vec!["client", "vanilla", "eoserv", "deep"]
    );
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    let _ = h.render();
    {
        let dialog = h.app().targets_dialog.as_ref().unwrap();
        assert_eq!(dialog.names, vec!["client", "vanilla", "eoserv", "deep"]);
    }
    assert!(dialog_button(&mut h, "New").is_none(), "New removed");
    assert!(dialog_button(&mut h, "Add Target").is_none(), "Add removed");
    assert!(dialog_button(&mut h, "Restore Defaults").is_some());
    // Removing a default target can be undone with Restore Defaults.
    let row = h
        .app()
        .targets_dialog
        .as_ref()
        .unwrap()
        .names
        .iter()
        .position(|name| name == "deep")
        .unwrap();
    h.send(Msg::Work(WorkMsg::TargetsSelect(row)));
    let _ = h.render();
    let remove = h.app().targets_dialog.as_ref().unwrap().remove_button;
    h.click_widget(remove);
    let _ = h.render();
    assert_eq!(h.app().targets_dialog.as_ref().unwrap().names.len(), 3);
    let restore = h.app().targets_dialog.as_ref().unwrap().restore_button;
    assert!(h.ui()[restore].is_enabled(), "restore is offered");
    h.click_widget(restore);
    let _ = h.render();
    assert_eq!(
        h.app().targets_dialog.as_ref().unwrap().names,
        vec!["client", "vanilla", "eoserv", "deep"]
    );
    let cancel = dialog_button(&mut h, "Cancel").expect("Cancel targets dialog");
    h.click_widget(cancel);
    let _ = h.render();
    assert!(h.app().targets_dialog.is_none());
    edit_target_via_dialog(&mut h, "deep", "build/deep", 1, 1);
    // Screenshot the targets dialog with the valid target loaded.
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    let _ = h.render();
    let (select_row, list) = {
        let dialog = h.app().targets_dialog.as_ref().unwrap();
        let row = dialog.names.iter().position(|name| name == "deep").unwrap();
        (row, dialog.list)
    };
    h.ui()[list].select(Some(select_row));
    h.send(Msg::Work(WorkMsg::TargetsSelect(select_row)));
    let _ = h.render();
    save_app_screenshot(&mut h, "m11-b-targets.png");
    let ok = h.app().targets_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    let _ = h.render();
    {
        let manifest = &h.app().open.as_ref().unwrap().project.manifest;
        assert_eq!(
            eostudio_core::project::ordered_target_names(&manifest.targets),
            vec!["client", "vanilla", "eoserv", "deep"]
        );
        let target = &manifest.targets["deep"];
        assert_eq!(target.format, TargetFormat::Deep);
        assert_eq!(target.id_policy.as_str(), "compact");
        assert!(target.server_schema.is_some());
    }
    // The Build menu lists the plain target name.
    h.press_key(InputKey::Char('b'), Modifiers::ALT);
    let _ = h.render();
    let menu_items = h.menu_items();
    assert!(
        menu_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").contains("Build Deep Server")),
        "Build menu lists target: {menu_items:?}"
    );
    assert!(
        !menu_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").contains("Build deep")),
        "Build menu uses display names, not manifest keys: {menu_items:?}"
    );
    m47_v1_close_menus(&mut h);
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let manifest_text = fs::read_to_string(project_dir.join("eostudio.toml")).expect("manifest");
    assert!(manifest_text.contains("[targets.deep]"));
    assert!(!manifest_text.contains("target_game_version"));

    // Build dialog end to end: select Deep Server, validation blocks, the
    // prompt offers Build anyway.
    h.send(Msg::Menu(MenuMsg::BuildProject));
    let _ = h.render();
    assert!(h.app().build_dialog.is_some(), "Build dialog opens");
    {
        let dialog = h.app().build_dialog.as_ref().unwrap();
        assert_eq!(dialog.names, vec!["client", "vanilla", "eoserv", "deep"]);
    }
    let deep_row = h
        .app()
        .build_dialog
        .as_ref()
        .unwrap()
        .names
        .iter()
        .position(|name| name == "deep")
        .unwrap();
    h.send(Msg::Work(WorkMsg::BuildSelect(deep_row)));
    let _ = h.render();
    let build_ok = h.app().build_dialog.as_ref().unwrap().ok;
    assert!(h.ui()[build_ok].is_enabled());
    save_app_screenshot(&mut h, "m11-b-build.png");
    h.click_widget(build_ok);
    let yes = wait_for_visible_button(&mut h, "Build Anyway");
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Build blocked")),
        "blocked build logged"
    );
    h.click_widget(yes);
    wait_until(&mut h, "override build to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built target `Deep Server`"))
            && app
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport)
    });
    let _ = h.render();
    let output = project_dir.join("build/deep");
    assert!(output.is_dir(), "build output folder written");
    assert!(output.join("pub/serv_shops.epf").is_file());
    assert!(output.join("migrations/id-mapping.json").is_file());
    assert!(
        output.join("migrations/eo-verity-sqlite.sql").is_file(),
        "SQLite migration script generated"
    );
    assert!(
        output.join("migrations/eo-verity-mysql.sql").is_file(),
        "MySQL migration script generated"
    );
    {
        let loss = open_loss_doc(&h);
        assert!(
            !loss.content.migrations.is_empty(),
            "migration scripts listed"
        );
        assert_eq!(loss.content.migrations.len(), 2);
        assert!(
            loss.content.heading.contains("Build Deep Server"),
            "loss heading uses the plain target name: {}",
            loss.content.heading
        );
        let migration_link = loss.migration_links[0];
        h.click_widget(migration_link);
        let _ = h.render();
        let opened = h
            .app()
            .build_state
            .last_opened_folder
            .clone()
            .expect("Open folder records the folder");
        assert!(
            opened.ends_with("/migrations"),
            "opened migrations folder: {opened}"
        );
    }
    save_app_screenshot(&mut h, "m11-b-loss-report-migrations.png");
}

#[test]
fn m11_b_build_without_validation_errors() {
    let temp = TempDir::new("m11-b-build-clean");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let project_dir = new_empty_project(&temp, "empty");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    let _ = h.render();
    assert_eq!(
        eostudio_core::project::ordered_target_names(
            &h.app().open.as_ref().unwrap().project.manifest.targets
        ),
        vec!["client", "vanilla", "eoserv", "deep"]
    );
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    wait_until(&mut h, "clean build to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built target `Vanilla Server`"))
            && app
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport)
    });
    let _ = h.render();
    assert!(
        !h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Build blocked")),
        "clean build is not blocked by validation"
    );
    assert!(
        h.app().build_state.pending_override.is_none(),
        "no override was needed"
    );
    assert!(dialog_button(&mut h, "Build Anyway").is_none());
    assert!(project_dir.join("build/vanilla").is_dir());
    let loss = open_loss_doc(&h);
    assert!(loss.content.heading.contains("Build Vanilla Server"));

    // Build All runs all four default targets through the same background path.
    h.send(Msg::Menu(MenuMsg::BuildAll));
    wait_until(&mut h, "build all to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built 4 targets"))
    });
    let _ = h.render();
    for label in ["Client", "Vanilla Server", "EOSERV Server", "Deep Server"] {
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.contains(&format!("Built {label} into"))),
            "Build All built {label}: {:?}",
            h.app().output_lines
        );
    }
    assert!(open_loss_doc(&h).content.heading.contains("Build All"));
}

#[test]
fn project_setup_real_import_builds_all_four_default_targets() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping project_setup_real_import_builds_all_four_default_targets: server data missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping project_setup_real_import_builds_all_four_default_targets: client data missing"
        );
        return;
    };
    let temp = TempDir::new("project-setup-build-all");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let client_source = temp.path.join("client_source");
    copy_client_sources(&client_dir, &client_source);
    let target = temp.path.join("imported_project");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();
    import_via_dialog(&mut h, 0, &server, &target, 1, None);
    {
        let open = h.app().open.as_ref().expect("imported project open");
        assert_eq!(open.path, target);
        assert_eq!(
            eostudio_core::project::ordered_target_names(&open.project.manifest.targets),
            vec!["client", "vanilla", "eoserv", "deep"]
        );
    }
    {
        let manifest = fs::read_to_string(target.join("eostudio.toml")).expect("manifest");
        for key in ["client", "vanilla", "eoserv", "deep"] {
            assert!(manifest.contains(&format!("[targets.{key}]")), "{manifest}");
        }
        assert!(!manifest.contains("target_game_version"), "{manifest}");
    }
    import_into_open_dialog(&mut h, 1, &client_source, 1, false, None);
    assert_eq!(
        eostudio_core::project::ordered_target_names(
            &h.app().open.as_ref().unwrap().project.manifest.targets
        ),
        vec!["client", "vanilla", "eoserv", "deep"]
    );

    h.send(Msg::Menu(MenuMsg::BuildProject));
    let _ = h.render();
    let (all, names) = {
        let dialog = h.app().build_dialog.as_ref().expect("Build dialog opens");
        (dialog.all, dialog.names.clone())
    };
    assert_eq!(names, vec!["client", "vanilla", "eoserv", "deep"]);
    h.click_widget(all);
    let _ = h.render();
    if let Some(yes) = dialog_button(&mut h, "Build Anyway") {
        h.click_widget(yes);
    } else {
        let deadline = Instant::now() + Duration::from_secs(60);
        while dialog_button(&mut h, "Build Anyway").is_none() && Instant::now() < deadline {
            if h.app().build_state.active_token.is_none()
                && h.app()
                    .output_lines
                    .iter()
                    .any(|line| line.contains("Built 4 targets"))
            {
                break;
            }
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        if let Some(yes) = dialog_button(&mut h, "Build Anyway") {
            h.click_widget(yes);
        }
    }
    wait_until(&mut h, "four-target import build to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built 4 targets"))
            && app
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport)
    });
    let _ = h.render();
    assert!(target.join("build/client/pub/dat001.eif").is_file());
    assert!(target.join("build/client/data/dat001.edf").is_file());
    assert!(target.join("build/vanilla/pub/dat001.eif").is_file());
    assert!(target.join("build/eoserv/shops.ini").is_file());
    assert!(target.join("build/deep/pub/serv_shops.epf").is_file());
    let loss = open_loss_doc(&h);
    assert!(
        loss.content.heading.contains("Build All"),
        "{}",
        loss.content.heading
    );
    for label in ["Client", "Vanilla Server", "EOSERV Server", "Deep Server"] {
        assert!(
            loss.content.heading.contains(label),
            "Build All heading lists {label}: {}",
            loss.content.heading
        );
    }
}

#[test]
#[ignore = "project setup screenshot review (writes project-setup-*.png; run with --ignored)"]
fn project_setup_dialog_screenshots() {
    let temp = TempDir::new("project-setup-shots");
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let config = temp.path.join(format!("config-{label}"));
        fs::create_dir_all(&config).expect("create config dir");
        let project_dir = temp.path.join(format!("project-{label}"));
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        let form = h.app().form;
        h.ui().set_form_size(form, width, height);
        let _ = h.render();
        let _ = h.render();

        h.send(Msg::Menu(MenuMsg::NewProject));
        let _ = h.render();
        let _ = h.render();
        if let Some(dialog) = h.app().new_project_dialog.as_ref() {
            let (folder_edit, name_edit, ok) = (dialog.folder_edit, dialog.name_edit, dialog.ok);
            let folder_text = project_dir.to_string_lossy().into_owned();
            set_edit_text(&mut h, folder_edit, &folder_text);
            h.send(Msg::Work(WorkMsg::NewProjectFolder(folder_text)));
            set_edit_text(&mut h, name_edit, "Harbor World");
            h.send(Msg::Work(WorkMsg::NewProjectName(
                "Harbor World".to_owned(),
            )));
            let _ = h.render();
            save_app_screenshot(&mut h, &format!("project-setup-{label}-new-project.png"));
            h.click_widget(ok);
            wait_for_open(&mut h);
            let _ = h.render();
        } else {
            panic!("New Project dialog did not open");
        }

        h.send(Msg::Menu(MenuMsg::ManageTargets));
        let _ = h.render();
        let _ = h.render();
        assert!(h.app().targets_dialog.is_some(), "Targets dialog opens");
        save_app_screenshot(&mut h, &format!("project-setup-{label}-targets.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        assert!(h.app().targets_dialog.is_none(), "Esc closes Targets");

        h.send(Msg::Menu(MenuMsg::BuildProject));
        let _ = h.render();
        let _ = h.render();
        assert!(h.app().build_dialog.is_some(), "Build dialog opens");
        save_app_screenshot(&mut h, &format!("project-setup-{label}-build.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        assert!(h.app().build_dialog.is_none(), "Esc closes Build");
    }
}

#[test]
fn m11_b_settings_dialog_preferences_folders_recent_and_layout_reset() {
    let temp = TempDir::new("m11-b-settings");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    {
        let mut settings = Settings::default();
        settings.recent_projects.push("/projects/old".to_owned());
        settings.default_projects_folder = "/projects".to_owned();
        settings.default_import_folder = "/imports".to_owned();
        settings.default_export_folder = "/exports".to_owned();
        settings.save().expect("seed settings");
    }
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();

    // Make a custom layout so reset layout has something to clear.
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    let _ = h.render();
    assert!(h.app().settings.dock_layout.is_some());

    h.send(Msg::Menu(MenuMsg::Options));
    let _ = h.render();
    assert!(h.app().settings_dialog.is_some(), "Options dialog opens");
    let (projects_edit, import_edit, export_edit) = {
        let dialog = h.app().settings_dialog.as_ref().unwrap();
        (dialog.projects_edit, dialog.import_edit, dialog.export_edit)
    };
    let new_projects = temp.path.join("projects");
    let new_import = temp.path.join("imports");
    let new_export = temp.path.join("exports");
    set_edit_text(&mut h, projects_edit, &new_projects.to_string_lossy());
    h.send(Msg::Work(WorkMsg::SettingsProjectsFolder(
        new_projects.to_string_lossy().into_owned(),
    )));
    set_edit_text(&mut h, import_edit, &new_import.to_string_lossy());
    h.send(Msg::Work(WorkMsg::SettingsImportFolder(
        new_import.to_string_lossy().into_owned(),
    )));
    set_edit_text(&mut h, export_edit, &new_export.to_string_lossy());
    h.send(Msg::Work(WorkMsg::SettingsExportFolder(
        new_export.to_string_lossy().into_owned(),
    )));
    h.send(Msg::Work(WorkMsg::SettingsResetLayout));
    h.send(Msg::Work(WorkMsg::SettingsClearRecent));
    let _ = h.render();
    save_app_screenshot(&mut h, "m11-b-settings.png");

    let ok = dialog_button(&mut h, "OK").expect("Options OK button");
    h.click_widget(ok);
    let _ = h.render();
    assert!(h.app().settings_dialog.is_none());
    let loaded = Settings::load();
    assert_eq!(
        loaded.default_projects_folder,
        new_projects.to_string_lossy()
    );
    assert_eq!(loaded.default_import_folder, new_import.to_string_lossy());
    assert_eq!(loaded.default_export_folder, new_export.to_string_lossy());
    assert!(loaded.recent_projects.is_empty());
    assert!(loaded.dock_layout.is_none());
    let dock = h.app().dock;
    let output_id = crate::shell::dock::OUTPUT_ID;
    assert_eq!(h.ui()[dock].is_panel_closed(output_id), Some(false));
    // Folder browse targets resolve through the shared picker.
    h.send(Msg::Menu(MenuMsg::Options));
    let _ = h.render();
    let browse =
        dialog_button(&mut h, "Browse\u{2026}").or_else(|| dialog_button(&mut h, "Browse…"));
    if let Some(browse) = browse {
        h.click_widget(browse);
        let _ = h.render();
        assert!(
            h.app().folder_pick.is_some(),
            "folder picker opens from Options"
        );
        h.send(Msg::Work(WorkMsg::FolderDialogResult(
            bevel::FolderDialogResult::Cancelled,
        )));
        let _ = h.render();
        assert!(h.app().folder_pick.is_none());
    }
    h.send(Msg::Work(WorkMsg::SettingsResult(ModalResult::Cancel)));
    let _ = h.render();
    assert!(h.app().settings_dialog.is_none());
}

#[test]
fn fb_import_open_project_conflict_skip_and_overwrite() {
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb_import_open_project_conflict: client data missing");
        return;
    };
    let Some(server_dir) = eostudio_testdata::server() else {
        eprintln!("skipping fb_import_open_project_conflict: server data missing");
        return;
    };
    for overwrite in [false, true] {
        let label = if overwrite { "overwrite" } else { "skip" };
        let temp = TempDir::new(&format!("fb-import-conflict-{label}"));
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("create config dir");
        let client_source = temp.path.join("client_source");
        copy_client_sources(&client_dir, &client_source);
        let project_dir = new_empty_project_preset(&temp, "project", "0.0.28");
        let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
        wait_for_open(&mut h);
        let _ = h.render();

        import_into_open_dialog(&mut h, 1, &client_source, 1, overwrite, None);
        let client_item = {
            let open = h.app().open.as_ref().expect("project still open");
            assert_eq!(open.path, project_dir, "import stayed in the open project");
            let items = open.project.tables.get("items").expect("items from client");
            assert!(!items.is_empty(), "client pubs imported");
            items.keys().next().cloned().expect("client item key")
        };
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.contains("conflicts (Skip)")
                    || line.contains("conflicts (Overwrite)")),
            "client import reported added/overwritten/skipped counts in Output"
        );

        import_into_open_dialog(
            &mut h,
            0,
            &server_dir,
            1,
            overwrite,
            (!overwrite).then_some("fb-import-dialog-open-project.png"),
        );
        let open = h
            .app()
            .open
            .as_ref()
            .expect("project open after server import");
        assert_eq!(
            open.path, project_dir,
            "server import stayed in open project"
        );
        let items = open.project.tables.get("items").expect("items table");
        assert!(
            items.contains_key(&client_item),
            "expected client item record remains present"
        );
        assert!(
            open.project
                .tables
                .get("shops")
                .is_some_and(|shops| !shops.is_empty()),
            "server records added"
        );
        let expected = if overwrite {
            "conflicts (Overwrite)"
        } else {
            "conflicts (Skip)"
        };
        let output = h.app().output_lines.join("\n");
        assert!(
            output.contains(expected)
                && output.contains("added")
                && output.contains("overwritten")
                && output.contains("skipped"),
            "conflict counts in Output:\n{output}"
        );
        let loss = open_loss_doc(&h);
        assert!(
            loss.content
                .notes
                .iter()
                .any(|note| note.contains(expected) && note.contains("skipped")),
            "conflict counts in loss notes: {:?}",
            loss.content.notes
        );
        if !overwrite {
            assert!(
                output.contains("0 overwritten") || output.contains("overwritten, 0 skipped"),
                "Skip import reports skips: {output}"
            );
        } else {
            assert!(
                output.contains("0 skipped") || output.contains("skipped"),
                "Overwrite import reports counts: {output}"
            );
        }
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.contains("reloaded it from disk")),
            "open-project import reports the reload"
        );
    }
}

#[test]
#[ignore = "UX dialogs screenshot tour (writes PNGs to target/review; run with --ignored)"]
fn ux_dialogs_screenshot_tour() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_dialogs_screenshot_tour: server test data is missing");
        return;
    };
    let temp = TempDir::new("ux-dialogs-shots");

    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let project_dir = temp.path.join(format!("project-{label}"));
        import_test_project(&server, &project_dir);
        let config = temp.path.join(format!("config-{label}"));
        fs::create_dir_all(&config).expect("create config dir");
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();

        let shot = |h: &mut Harness<App>, name: &str| {
            save_app_screenshot(h, &format!("ux-dialogs-{label}-{name}.png"));
        };

        // New Project, Import and Open Project before any project is open.
        h.send(Msg::Menu(MenuMsg::NewProject));
        let _ = h.render();
        shot(&mut h, "new-project");
        // Validation state with an existing non-empty folder and empty name.
        if let Some(dialog) = h.app().new_project_dialog.as_ref() {
            let (folder_edit, name_edit) = (dialog.folder_edit, dialog.name_edit);
            set_edit_text(&mut h, folder_edit, &project_dir.to_string_lossy());
            h.send(Msg::Work(WorkMsg::NewProjectFolder(
                project_dir.to_string_lossy().into_owned(),
            )));
            set_edit_text(&mut h, name_edit, "");
            h.send(Msg::Work(WorkMsg::NewProjectName(String::new())));
            let _ = h.render();
            shot(&mut h, "new-project-validation");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
        }
        h.send(Msg::Menu(MenuMsg::ImportProject(0)));
        let _ = h.render();
        if let Some(dialog) = h.app().import_dialog.as_ref() {
            let (source_edit, target_edit) = (dialog.source_edit, dialog.target_edit);
            let source = server.to_string_lossy().into_owned();
            let target = temp.path.join("import_target");
            set_edit_text(&mut h, source_edit, &source);
            h.send(Msg::Work(WorkMsg::ImportSource(source)));
            set_edit_text(&mut h, target_edit, &target.to_string_lossy());
            h.send(Msg::Work(WorkMsg::ImportTarget(
                target.to_string_lossy().into_owned(),
            )));
            h.ui()[source_edit].select(0, 0);
            h.ui()[target_edit].select(0, 0);
            let _ = h.render();
        }
        shot(&mut h, "import");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::OpenProject));
        let _ = h.render();
        shot(&mut h, "open-project");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Open the imported project (not a git repository).
        h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
        wait_for_open(&mut h);
        let git_panel = h.app().git_panel;
        h.ui().activate_panel(git_panel);
        let _ = h.render();
        let _ = h.render();
        shot(&mut h, "git-no-repo");

        let item_key = h
            .app()
            .open
            .as_ref()
            .and_then(|open| {
                open.project.tables.get("items").and_then(|items| {
                    items
                        .keys()
                        .find(|key| !open.refs.refs_to("items", key).is_empty())
                        .cloned()
                })
            })
            .or_else(|| {
                h.app()
                    .open
                    .as_ref()?
                    .project
                    .tables
                    .get("items")?
                    .keys()
                    .next()
                    .cloned()
            })
            .expect("an item to reference in dialogs");

        // Delete-with-references and Rename dialogs.
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::Delete,
            node_key: format!("record:items:{item_key}"),
        }));
        let _ = h.render();
        shot(&mut h, "delete-dialog");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::RenameKey,
            node_key: format!("record:items:{item_key}"),
        }));
        let _ = h.render();
        shot(&mut h, "rename-dialog");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // New Map / Quest / Help dialogs.
        for (node, name) in [
            ("table:maps", "new-map"),
            ("table:quests", "new-quest"),
            ("table:help", "new-help"),
        ] {
            h.send(Msg::Tree(TreeMsg::ContextAction {
                action: TreeAction::New,
                node_key: node.to_owned(),
            }));
            let _ = h.render();
            shot(&mut h, name);
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
        }

        // Schema update from preset.
        h.send(Msg::Menu(MenuMsg::UpdateSchemas));
        let _ = h.render();
        h.send(Msg::Work(WorkMsg::SchemaUpdatePreset(0)));
        let _ = h.render();
        shot(&mut h, "schema-update");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Manage Targets, Build dialog and validation prompt (four defaults).
        h.send(Msg::Menu(MenuMsg::ManageTargets));
        let _ = h.render();
        shot(&mut h, "targets");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::BuildProject));
        let _ = h.render();
        shot(&mut h, "build");
        if let Some(build) = h.app().build_dialog.as_ref().map(|dialog| dialog.ok) {
            h.click_widget(build);
            let _ = h.render();
            let deadline = Instant::now() + Duration::from_secs(60);
            while dialog_button(&mut h, "Build Anyway").is_none() && Instant::now() < deadline {
                let _ = h.wait_for_message(Duration::from_millis(50));
            }
            let _ = h.render();
            shot(&mut h, "build-blocked");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
        }

        // Export dialog and the loss report tab.
        let out_dir = temp.path.join(format!("out_{label}"));
        export_via_dialog(
            &mut h,
            format_export_index(),
            &out_dir,
            Some(&format!("ux-dialogs-{label}-export.png")),
        );
        wait_until(&mut h, "loss report tab", |app| {
            app.documents
                .iter()
                .any(|document| document.key == DocKey::LossReport && document.loss.is_some())
        });
        if let Some(list) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::LossReport)
            .and_then(|document| document.loss.as_ref())
            .map(|loss| loss.list)
        {
            h.ui()[list].select(Some(0));
            h.send(Msg::Work(WorkMsg::LossSelect(0)));
        }
        let _ = h.render();
        let _ = h.render();
        shot(&mut h, "loss-report");

        // Options dialog.
        h.send(Msg::Menu(MenuMsg::Options));
        let _ = h.render();
        shot(&mut h, "settings");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Unsaved document, Close Project and Exit prompts.
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: item_key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: "Unsaved Item".to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
        h.press_key(InputKey::F(4), Modifiers::CTRL);
        let _ = h.render();
        shot(&mut h, "unsaved-document");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::CloseProject));
        let _ = h.render();
        shot(&mut h, "unsaved-close-project");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Exit));
        let _ = h.render();
        shot(&mut h, "unsaved-exit");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }
}

fn format_export_index() -> usize {
    // EOSERV / etheos export (ExportFormat::ALL order: Vanilla, Client, Eoserv, Deep).
    2
}

#[test]
fn ux_dialogs_unsaved_prompts_and_default_buttons() {
    let temp = TempDir::new("ux-dialogs-unsaved");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let project_dir = new_empty_project(&temp, "project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    let _ = h.render();

    // New record through the tree creates and opens an item document.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    let key = h
        .app()
        .open
        .as_ref()
        .and_then(|open| open.project.tables.get("items"))
        .and_then(|items| items.keys().next().cloned())
        .expect("new item record");
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Unsaved Sword".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();

    // Delete dialog: Enter is the safe default (Cancel), not Delete.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("record:items:{key}"),
    }));
    let _ = h.render();
    assert!(h.app().delete_dialog.is_some(), "delete dialog opens");
    assert!(h.find::<Button<Msg>>("Delete").is_some());
    assert!(h.find::<Button<Msg>>("Cancel").is_some());
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().delete_dialog.is_none(),
        "Enter cancels the delete dialog"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.tables["items"].contains_key(&key)),
        "Enter did not delete the record"
    );

    // Close Project prompt lists the unsaved document and offers Save / Don't Save / Cancel.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.find::<Button<Msg>>("Save").is_some());
    assert!(h.find::<Button<Msg>>("Don't Save").is_some());
    assert!(h.find::<Button<Msg>>("Cancel").is_some());
    let visible: Vec<_> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: Vec<String> = visible
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|caption| caption.contains("Unsaved Sword")),
        "prompt lists the unsaved document: {labels:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().open.is_some(), "Escape keeps the project open");
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == doc && document.dirty),
        "Escape keeps the document dirty"
    );

    // Exit prompt has the same choices and Escape cancels.
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(h.find::<Button<Msg>>("Save").is_some());
    let visible: Vec<_> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: Vec<String> = visible
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|caption| caption.contains("exiting EO Studio")),
        "exit prompt wording: {labels:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().open.is_some(), "Escape keeps the app open");

    // Don't Save closes the project without saving the dirty document.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    h.press_key(InputKey::Char('n'), Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().open.is_none(), "Don't Save closes the project");
    let saved =
        fs::read_to_string(project_dir.join(format!("items/{key}.toml"))).unwrap_or_default();
    assert!(
        !saved.contains("Unsaved Sword"),
        "Don't Save did not write the dirty document"
    );
}

#[test]
fn ux_new_project_uses_settings_folder_and_short_validation() {
    let temp = TempDir::new("ux-dialogs-new-project");
    let config = temp.path.join("config");
    let projects_root = temp.path.join("projects");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&projects_root).expect("create projects root");
    let _hooks = TestHooks::set(Some(config), None);
    let settings = Settings {
        default_projects_folder: projects_root.to_string_lossy().into_owned(),
        ..Settings::default()
    };
    settings.save().expect("save settings");
    let non_empty = temp.path.join("non_empty");
    fs::create_dir_all(&non_empty).expect("create non-empty dir");
    fs::write(non_empty.join("existing.txt"), "x").expect("write file");

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::NewProject));
    let _ = h.render();
    let dialog = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project opens");
    let folder_edit = dialog.folder_edit;
    let name_edit = dialog.name_edit;
    let validation = dialog.validation;
    let ok = dialog.ok;
    let expected_folder = projects_root.join("New Project");
    assert_eq!(
        h.ui()[folder_edit].text(),
        expected_folder.to_string_lossy(),
        "default folder from Options is the parent with a fresh project name"
    );
    assert!(h.ui()[ok].is_enabled());
    assert!(
        h.ui()[validation].caption().contains("Folder is available"),
        "{}",
        h.ui()[validation].caption()
    );

    set_edit_text(&mut h, folder_edit, &non_empty.to_string_lossy());
    h.send(Msg::Work(WorkMsg::NewProjectFolder(
        non_empty.to_string_lossy().into_owned(),
    )));
    let _ = h.render();
    assert!(!h.ui()[ok].is_enabled());
    assert!(
        h.ui()[validation].caption().contains("not empty")
            && h.ui()[validation]
                .caption()
                .contains("Choose a new or empty folder"),
        "{}",
        h.ui()[validation].caption()
    );
    set_edit_text(&mut h, name_edit, "");
    h.send(Msg::Work(WorkMsg::NewProjectName(String::new())));
    let _ = h.render();
    assert!(
        h.ui()[validation].caption().contains("project name"),
        "{}",
        h.ui()[validation].caption()
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().new_project_dialog.is_none(),
        "Esc closes New Project"
    );
}

#[test]
fn ux_import_build_targets_settings_copy_and_states() {
    let temp = TempDir::new("ux-dialogs-copy");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::ImportProject(0)));
    let _ = h.render();
    let (source_edit, target_edit, ok, status) = {
        let dialog = h.app().import_dialog.as_ref().expect("Import opens");
        (
            dialog.source_edit,
            dialog.target_edit,
            dialog.ok,
            dialog.status_label,
        )
    };
    let captions: Vec<String> = h
        .widgets::<bevel::RadioButton<Msg>>()
        .into_iter()
        .map(|button| h.ui()[button].caption().replace('&', ""))
        .collect();
    assert!(
        captions
            .iter()
            .any(|caption| caption.contains("Skip (keep existing)")),
        "{captions:?}"
    );
    assert!(
        captions
            .iter()
            .any(|caption| caption.contains("Overwrite (replace existing)")),
        "{captions:?}"
    );
    for label in crate::dialogs::messages::ImportFormat::ALL
        .iter()
        .map(|f| f.label())
    {
        assert!(
            !label.contains("REOSERV"),
            "Deep is not called REOSERV: {label}"
        );
    }
    assert!(
        crate::dialogs::messages::ImportFormat::Deep
            .label()
            .contains("EoPub serv_*.epf")
    );

    // Missing source folder is reported and disables Import.
    let missing = temp.path.join("does_not_exist");
    let target = temp.path.join("new_project");
    set_edit_text(&mut h, source_edit, &missing.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportSource(
        missing.to_string_lossy().into_owned(),
    )));
    set_edit_text(&mut h, target_edit, &target.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportTarget(
        target.to_string_lossy().into_owned(),
    )));
    let _ = h.render();
    assert!(!h.ui()[ok].is_enabled());
    assert!(
        h.ui()[status].caption().contains("does not exist"),
        "{}",
        h.ui()[status].caption()
    );
    // A real source folder enables Import and the status names format and schema.
    let source = temp.path.join("source");
    fs::create_dir_all(&source).expect("create source dir");
    set_edit_text(&mut h, source_edit, &source.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportSource(
        source.to_string_lossy().into_owned(),
    )));
    let _ = h.render();
    assert!(h.ui()[ok].is_enabled());
    assert!(
        h.ui()[status].caption().contains("Vanilla server"),
        "{}",
        h.ui()[status].caption()
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Build dialog is compact and explains IDs in plain words.
    drop(h);
    let project_dir = new_empty_project(&temp, "project");
    let _hooks = TestHooks::set(Some(temp.path.join("config2")), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::BuildProject));
    let _ = h.render();
    let (form, list, summary, ok) = {
        let dialog = h.app().build_dialog.as_ref().expect("Build dialog opens");
        (dialog.form, dialog.list, dialog.summary, dialog.ok)
    };
    assert!(
        h.form_rect(form).is_some_and(|rect| rect.height < 330),
        "Build dialog is compact for the four default targets"
    );
    let summary_text = h.ui()[summary].caption().to_owned();
    assert!(
        summary_text.contains("Existing numeric IDs are kept")
            && !summary_text.contains("id policy"),
        "summary explains IDs plainly: {summary_text}"
    );
    let columns: Vec<String> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    assert!(
        !columns.iter().any(|caption| caption == "Id policy"),
        "no jargon Id policy column: {columns:?}"
    );
    assert!(dialog_button(&mut h, "Manage Targets\u{2026}").is_some());
    assert!(h.ui()[ok].is_enabled());

    // Settings has visible default hints and pending reset wording.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Options));
    let _ = h.render();
    let visible: Vec<_> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let label_texts: Vec<String> = visible
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    assert!(
        label_texts
            .iter()
            .any(|caption| caption.contains("Leave a folder blank to use the default")),
        "{label_texts:?}"
    );
    assert!(
        label_texts
            .iter()
            .any(|caption| caption.contains("Restore the default dock arrangement")),
        "{label_texts:?}"
    );
    h.send(Msg::Work(WorkMsg::SettingsResetLayout));
    let _ = h.render();
    let layout_label = h.app().settings_dialog.as_ref().unwrap().layout_label;
    let caption = h.ui()[layout_label].caption().to_owned();
    assert!(
        caption.contains("pending") && !caption.contains("when you click OK"),
        "reset wording: {caption}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}
