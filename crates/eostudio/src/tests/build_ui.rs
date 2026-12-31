use super::harness::*;

use bevel::{Button, ComboBox, Edit, ModalResult};
use eostudio_core::project::{Manifest, NativeFs, Project, TargetFormat, create_project_files};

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
    // A whole import and five builds: slow when other builds share the machine.
    let deadline = Instant::now() + Duration::from_secs(600);
    while !done(h.app()) {
        assert!(Instant::now() < deadline, "timed out waiting for {label}");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
}

fn set_edit_text(h: &mut Harness<App>, handle: Handle<Edit<Msg>>, text: &str) {
    h.ui()[handle].set_text(text);
}

fn set_combo(h: &mut Harness<App>, handle: Handle<ComboBox<Msg>>, row: usize) {
    h.ui()[handle].set_selected(Some(row));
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

fn open_import_dialog(h: &mut Harness<App>) {
    h.send(Msg::Menu(MenuMsg::ImportProject));
    h.paint();
    assert!(h.app().import_dialog.is_some(), "Import dialog opens");
}

fn add_import_paths(h: &mut Harness<App>, paths: &[PathBuf]) {
    h.send(Msg::Work(WorkMsg::ImportAddPaths(paths.to_vec())));
    h.paint();
    wait_for_import_scan(h);
}

fn import_row_index(h: &Harness<App>, label: &str) -> usize {
    h.app()
        .import_dialog
        .as_ref()
        .expect("Import dialog open")
        .rows
        .iter()
        .position(|row| row.info.label == label)
        .unwrap_or_else(|| panic!("no Import row `{label}`"))
}

fn select_import_row(h: &mut Harness<App>, row: usize) {
    let list = h.app().import_dialog.as_ref().expect("Import open").list;
    h.ui()[list].set_selected(Some(row));
    h.send(Msg::Work(WorkMsg::ImportSelect(Some(row))));
    h.paint();
}

fn set_import_target(h: &mut Harness<App>, target: &Path, name: Option<&str>) {
    let (target_edit, name_edit) = {
        let dialog = h.app().import_dialog.as_ref().expect("Import open");
        (dialog.target_edit, dialog.name_edit)
    };
    set_edit_text(h, target_edit, &target.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ImportProjectFolder(
        target.to_string_lossy().into_owned(),
    )));
    if let Some(name) = name {
        set_edit_text(h, name_edit, name);
        h.send(Msg::Work(WorkMsg::ImportProjectName(name.to_owned())));
    }
    h.paint();
}

fn wait_for_import(h: &mut Harness<App>, target: Option<&Path>) {
    wait_until(h, "import to finish", |app| {
        app.import_dialog.is_none()
            && app.build_state.active_token.is_none()
            && (app.open.is_some() || target.is_some())
    });
    if let Some(target) = target {
        wait_until(h, "imported project to open", |app| {
            app.open.as_ref().is_some_and(|open| open.path == target)
        });
    }
    h.paint();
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
    h.paint();
    let (output_edit, ok) = {
        let dialog = h.app().export_dialog.as_ref().expect("Export dialog opens");
        assert_eq!(dialog.format_index, format_index);
        (dialog.output_edit, dialog.ok)
    };
    set_edit_text(h, output_edit, &out_dir.to_string_lossy());
    h.send(Msg::Work(WorkMsg::ExportOutput(
        out_dir.to_string_lossy().into_owned(),
    )));
    h.ui()[output_edit].set_selection(0, 0);
    h.paint();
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
            h.paint();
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
    h.paint();
}

fn import_via_dialog(h: &mut Harness<App>, source: &Path, target: &Path, screenshot: Option<&str>) {
    open_import_dialog(h);
    set_import_target(h, target, Some("Imported Project"));
    add_import_paths(h, &[source.to_path_buf()]);
    h.paint();
    if let Some(name) = screenshot {
        save_app_screenshot(h, name);
    }
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    wait_for_import(h, Some(target));
    h.paint();
}

#[test]
fn m11_b_new_project_dialog_end_to_end() {
    let temp = TempDir::new("m11-b-new-project");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let project_dir = temp.path.join("harbor_world");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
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
    h.paint();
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
    h.paint();
    let create_enabled = {
        let ok = h.app().new_project_dialog.as_ref().unwrap().ok;
        h.ui()[ok].is_enabled()
    };
    assert!(create_enabled, "valid new project enables Create");
    save_app_screenshot(&mut h, "m11-b-new-project.png");

    let ok = h.app().new_project_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    wait_for_open(&mut h);
    h.paint();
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
    for target in ["client", "vanilla", "eoserv", "deep", "reoserv"] {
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
fn import_flow_server_folder_into_new_project() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_flow_server_folder_into_new_project: test data is missing");
        return;
    };
    let temp = TempDir::new("import-flow-server-new");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let target = temp.path.join("imported");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    let (empty_drop, list) = {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        (dialog.empty_drop, dialog.list)
    };
    assert!(h.ui()[empty_drop].is_visible(), "empty drop area is shown");
    assert!(!h.ui()[list].is_visible(), "row list is hidden while empty");
    set_import_target(&mut h, &target, Some("Harbor World"));
    add_import_paths(&mut h, std::slice::from_ref(&server));
    assert!(!h.ui()[empty_drop].is_visible());
    assert!(h.ui()[list].is_visible());
    {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        assert!(dialog.rows.iter().any(|row| row.info.label == "Items"));
        assert!(dialog.rows.iter().any(|row| row.info.label == "Map 5"));
        assert!(dialog.rows.iter().any(|row| row.info.label == "Quest 1"));
        assert!(dialog.rows.iter().any(|row| row.info.label == "Shops"));
        let not_imported = dialog
            .rows
            .iter()
            .find(|row| row.info.label.starts_with("10 files were not imported"))
            .expect("unknown files are reported in one row");
        assert!(!not_imported.info.selectable());
        assert!(
            not_imported.info.tooltip(0).contains("pub/dbb001.ebf"),
            "names are listed in the detail: {}",
            not_imported.info.tooltip(0)
        );
        assert_eq!(dialog.preset_detection.choices, vec!["0.3.x", "0.0.28"]);
        assert!(dialog.preset_detection.is_ambiguous());
        let preset_combo = dialog.preset_combo;
        assert!(h.ui()[preset_combo].is_visible());
    }
    save_app_screenshot(&mut h, "import-flow-server-new.png");
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    assert!(
        h.ui()[ok].is_enabled(),
        "valid new project import is enabled"
    );
    h.click_widget(ok);
    wait_for_import(&mut h, Some(&target));
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(open.path, target);
    assert_eq!(open.project.manifest.name, "Harbor World");
    assert_eq!(open.project.manifest.preset, "0.3.x");
    assert_eq!(open.project.tables["items"].len(), 490);
    assert_eq!(open.project.tables["npcs"].len(), 302);
    assert_eq!(open.project.map_documents.len(), 282);
    assert_eq!(open.project.quests.len(), 36);
    assert!(
        fs::read_to_string(target.join("eostudio.toml"))
            .expect("manifest")
            .contains("name = \"Harbor World\"")
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Importing Items")),
        "progress lines are logged to Output"
    );
    let loss = open_loss_doc(&h);
    assert!(loss.content.heading.contains("Import (preset 0.3.x)"));
    assert!(loss.content.report.is_empty());
    assert!(
        loss.content
            .notes
            .iter()
            .any(|note| note.contains("counts:") && note.contains("items=490"))
    );
    h.paint();
}

#[test]
fn import_flow_dialog_shows_not_imported_server_and_client_files() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping import_flow_dialog_shows_not_imported_server_and_client_files: server data missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping import_flow_dialog_shows_not_imported_server_and_client_files: client data missing"
        );
        return;
    };
    let temp = TempDir::new("import-flow-other-files");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    add_import_paths(&mut h, &[server, client_dir]);
    let row_index = {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        assert!(
            !dialog
                .rows
                .iter()
                .any(|row| row.info.label.contains("Other ")),
            "no other-files rows remain"
        );
        let row = dialog
            .rows
            .iter()
            .position(|row| {
                row.info
                    .label
                    .ends_with("files were not imported because EO Studio doesn't edit them")
            })
            .expect("not imported row");
        assert!(!dialog.rows[row].info.selectable());
        let tooltip = dialog.rows[row].info.tooltip(0);
        assert!(tooltip.contains("pub/dbb001.ebf"), "{tooltip}");
        assert!(tooltip.contains("sfx/sfx001.wav"), "{tooltip}");
        row
    };
    select_import_row(&mut h, row_index);
    {
        let detail = h.app().import_dialog.as_ref().unwrap().detail;
        let text = h.ui()[detail].caption().to_owned();
        assert!(text.contains("pub/dbb001.ebf"), "{text}");
        assert!(text.contains("sfx/sfx001.wav"), "{text}");
    }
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
    h.paint();
    import_via_dialog(&mut h, &source_copy, &target, None);
    let open = h.app().open.as_ref().unwrap();
    assert!(
        open.project
            .client_files
            .keys()
            .any(|path| path.starts_with("strings/") || path.starts_with("help/")),
        "client data imported"
    );
    let loss = open_loss_doc(&h);
    assert!(loss.content.heading.contains("Import"));
    assert!(
        open.project
            .client_files
            .keys()
            .any(|path| path == "strings/dat001.toml"),
        "EDF text imported"
    );
    assert!(
        open.project
            .client_files
            .keys()
            .any(|path| path == "help/FAQ.txt"),
        "EHF help imported"
    );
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
    real_import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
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
        let categories = open_loss_doc(&h).categories.clone();
        let changes = open_loss_doc(&h).changes.clone();
        let columns: Vec<String> = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        for expected in ["Record", "Field", "Change"] {
            assert!(
                columns.iter().any(|column| column == expected),
                "loss report has a {expected} column: {columns:?}"
            );
        }
        assert!(
            !columns.iter().any(|column| column == "What"),
            "the category is the group heading, not a repeated What column: {columns:?}"
        );
        assert!(
            !columns.iter().any(|column| column == "Code"),
            "internal codes are not a table column: {columns:?}"
        );
        let rect = h.widget_rect(list).expect("loss report list");
        let total: i32 = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.width())
            .sum();
        let border = h.ui().theme_metrics().field_border.max(0) * 2;
        assert!(
            total <= rect.width - border && total + 16 >= rect.width - border,
            "loss report columns fill the list: {total} in {}",
            rect.width
        );
        let mut checked_drop = false;
        for (index, issue) in report.issues.iter().enumerate() {
            let label = labels.get(index).expect("record display label");
            assert!(!label.is_empty(), "every loss row has a record: {issue:?}");
            let category = categories.get(index).expect("plain category");
            assert!(
                !category.is_empty()
                    && !category.contains('-')
                    && !category.contains('_')
                    && !category.contains('`'),
                "category is plain language: {category:?}"
            );
            let item = h.ui()[list].item(index);
            let cells: Vec<String> = (0..columns.len())
                .map(|column| {
                    if column == 0 {
                        item.caption().to_owned()
                    } else {
                        item.text(column).to_owned()
                    }
                })
                .collect();
            assert!(
                !cells.iter().any(|cell| cell == category),
                "loss row {index} does not repeat its group heading {category:?}: {cells:?}"
            );
            if issue.file == "drops.ini" && issue.code == "drop-rate-normalised" {
                checked_drop = true;
                assert!(
                    !label.chars().all(|ch| ch.is_ascii_digit()),
                    "drop loss record is not a raw numeric id: {label:?}"
                );
                assert!(
                    !label.contains('(') && !label.contains('_'),
                    "drop loss record shows a plain display name: {label:?}"
                );
                let change = changes.get(index).expect("change text");
                assert!(
                    change.contains('%') && change.contains(" to "),
                    "drop odds are shown as percentages: {change:?}"
                );
                assert!(
                    !change.contains("/64000"),
                    "raw drop fractions stay in the technical detail: {change:?}"
                );
            }
            if issue.table == "formulas" {
                assert!(
                    issue.code != "formula-conversion" || !label.is_empty(),
                    "formula rows name their formula: {issue:?}"
                );
                let field = open_loss_doc(&h).field_labels[index].clone();
                assert!(
                    !field.contains('`') && !field.contains("formula"),
                    "formula row field is readable: {field:?}"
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
            groups.iter().all(|group| group.caption().contains(" (")),
            "group headings carry entry counts: {groups:?}"
        );
        assert!(
            groups
                .iter()
                .all(|group| !group.caption().contains(".ini") && !group.caption().contains('-')),
            "group headings name plain categories, not files or codes: {groups:?}"
        );
        let titles: Vec<String> = groups
            .iter()
            .map(|group| group.caption().to_owned())
            .collect();
        for category in &open_loss_doc(&h).categories {
            assert!(
                titles.iter().any(|title| title.contains(category)),
                "every category heads its group: {category:?} in {titles:?}"
            );
        }
    }
    {
        h.send(Msg::Work(WorkMsg::LossSelect(0)));
        h.paint();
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
            caption.contains("Technical details")
                && caption.contains("Code:")
                && caption.contains("File:")
                && caption.contains(&issue.detail),
            "detail pane shows the readable text and technical detail: {caption}"
        );
    }
    assert!(
        open_loss_doc(&h)
            .content
            .heading
            .starts_with("Export to EOSERV"),
        "loss heading names the export action and format: {}",
        open_loss_doc(&h).content.heading
    );
    {
        let panel = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::LossReport)
            .map(|document| document.panel)
            .expect("loss report document");
        assert_eq!(h.ui()[panel].caption(), "Export Report");
    }

    // Sorting and link activation on the loss tab.
    h.send(Msg::Work(WorkMsg::LossSort(2)));
    h.paint();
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
    h.paint();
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
    h.paint();
    assert!(h.app().loss_file_dialog.is_some());
    let json_path = temp.path.join("loss-report.json");
    h.send(Msg::Work(WorkMsg::LossFileDialogResult(
        bevel::FileDialogResult::Save {
            path: json_path.to_string_lossy().into_owned(),
            filter: 0,
        },
    )));
    h.paint();
    let json = fs::read_to_string(&json_path).expect("loss JSON written");
    assert!(json.contains("\"issues\""));
    assert_eq!(
        open_loss_doc(&h).exported_json.as_deref(),
        Some(json_path.to_string_lossy().as_ref())
    );

    // Import the exported EOSERV folder into a fresh project (close the open
    // project first so the dialog offers the New project folder field).
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
    let imported = temp.path.join("imported_eoserv");
    import_via_dialog(&mut h, &out_dir, &imported, None);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(open.path, imported);
        assert!(!open.project.tables["items"].is_empty());
    }
    assert!(open_loss_doc(&h).content.heading.contains("Import"));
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
    real_import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
    export_via_dialog(&mut h, 3, &out_dir, None);
    assert!(
        out_dir.join("pub/serv_shops.epf").is_file(),
        "Deep export writes serv_shops.epf"
    );
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
    let imported = temp.path.join("imported_deep");
    import_via_dialog(&mut h, &out_dir, &imported, None);
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(open.path, imported);
    assert!(!open.project.tables["shops"].is_empty());
    assert!(open_loss_doc(&h).content.heading.contains("Import"));
}

fn edit_target_via_dialog(
    h: &mut Harness<App>,
    key: &str,
    output: &str,
    id_policy_index: usize,
    server_schema_index: usize,
) {
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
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
    h.paint();
    set_edit_text(h, output_edit, output);
    h.send(Msg::Work(WorkMsg::TargetsOutput(output.to_owned())));
    set_combo(h, id_policy_combo, id_policy_index);
    h.send(Msg::Work(WorkMsg::TargetsIdPolicy(id_policy_index)));
    set_combo(h, server_schema_combo, server_schema_index);
    h.send(Msg::Work(WorkMsg::TargetsServerSchema(server_schema_index)));
    h.paint();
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
    h.paint();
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
    h.paint();

    // Every new project starts with the five fixed targets; edit the Deep
    // target to compact ids with eo-verity SQLite/MySQL migrations.
    assert_eq!(
        eostudio_core::project::ordered_target_names(
            &h.app().open.as_ref().unwrap().project.manifest.targets
        ),
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    {
        let dialog = h.app().targets_dialog.as_ref().unwrap();
        assert_eq!(
            dialog.names,
            vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
        );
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
    h.paint();
    let remove = h.app().targets_dialog.as_ref().unwrap().remove_button;
    h.click_widget(remove);
    h.paint();
    assert_eq!(h.app().targets_dialog.as_ref().unwrap().names.len(), 4);
    let restore = h.app().targets_dialog.as_ref().unwrap().restore_button;
    assert!(h.ui()[restore].is_enabled(), "restore is offered");
    h.click_widget(restore);
    h.paint();
    assert_eq!(
        h.app().targets_dialog.as_ref().unwrap().names,
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );
    let cancel = dialog_button(&mut h, "Cancel").expect("Cancel targets dialog");
    h.click_widget(cancel);
    h.paint();
    assert!(h.app().targets_dialog.is_none());
    edit_target_via_dialog(&mut h, "deep", "build/deep", 1, 1);
    // Screenshot the targets dialog with the valid target loaded.
    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let (select_row, list) = {
        let dialog = h.app().targets_dialog.as_ref().unwrap();
        let row = dialog.names.iter().position(|name| name == "deep").unwrap();
        (row, dialog.list)
    };
    h.ui()[list].set_selected(Some(select_row));
    h.send(Msg::Work(WorkMsg::TargetsSelect(select_row)));
    h.paint();
    save_app_screenshot(&mut h, "m11-b-targets.png");
    let ok = h.app().targets_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    h.paint();
    {
        let manifest = &h.app().open.as_ref().unwrap().project.manifest;
        assert_eq!(
            eostudio_core::project::ordered_target_names(&manifest.targets),
            vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
        );
        let target = &manifest.targets["deep"];
        assert_eq!(target.format, TargetFormat::Deep);
        assert_eq!(target.id_policy.as_str(), "compact");
        assert!(target.server_schema.is_some());
    }
    // The Build menu lists the plain target name.
    open_main_menu(&mut h, 'b');
    h.paint();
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
    h.paint();
    let manifest_text = fs::read_to_string(project_dir.join("eostudio.toml")).expect("manifest");
    assert!(manifest_text.contains("[targets.deep]"));
    assert!(!manifest_text.contains("target_game_version"));

    // Build dialog end to end: select Deep Server, validation blocks, the
    // prompt offers Build anyway.
    h.send(Msg::Menu(MenuMsg::BuildProject));
    h.paint();
    assert!(h.app().build_dialog.is_some(), "Build dialog opens");
    {
        let dialog = h.app().build_dialog.as_ref().unwrap();
        assert_eq!(
            dialog.names,
            vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
        );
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
    h.paint();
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
                .any(|line| line.contains("Built Deep Server:"))
            && app
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport)
    });
    h.paint();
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
        h.paint();
        let opened = h
            .app()
            .build_state
            .last_opened_folder
            .clone()
            .expect("Open folder records the folder");
        assert!(
            Path::new(&opened).ends_with("migrations"),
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
    h.paint();
    assert_eq!(
        eostudio_core::project::ordered_target_names(
            &h.app().open.as_ref().unwrap().project.manifest.targets
        ),
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    wait_until(&mut h, "clean build to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built Vanilla Server:"))
    });
    h.paint();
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
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::LossReport),
        "a clean build with no losses does not open the report tab"
    );
    let status = h.app().status;
    let message = h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or("")
        .to_owned();
    assert!(
        message.starts_with("Built Vanilla Server: ")
            && message.contains(" files, ")
            && message.contains(" changed"),
        "status bar summarizes the build result: {message}"
    );
    assert!(
        h.ui()[status].panel_visible(crate::shell::status::REPORT_LINK)
            && h.ui()[status].panel_visible(crate::shell::status::FOLDER_LINK),
        "status bar shows report and folder links"
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.starts_with("Built Vanilla Server: ")),
        "Output summarizes the build result: {:?}",
        h.app().output_lines
    );

    // The status bar's report link opens the report on demand.
    h.send(Msg::Status(crate::msg::StatusMsg::PanelClick(
        crate::shell::status::REPORT_LINK,
    )));
    h.paint();
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::LossReport),
        "Report link opens the build report"
    );
    assert!(
        open_loss_doc(&h)
            .content
            .heading
            .contains("Build Vanilla Server")
    );

    // Build All runs all five default targets through the same background path.
    h.send(Msg::Menu(MenuMsg::BuildAll));
    wait_until(&mut h, "build all to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built 5 targets"))
    });
    h.paint();
    for label in ["Client", "Vanilla Server", "EOSERV Server", "Deep Server"] {
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.contains(&format!("Built {label}:"))),
            "Build All built {label}: {:?}",
            h.app().output_lines
        );
    }
    let status_text = h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or("")
        .to_owned();
    for label in ["Client", "Vanilla Server", "EOSERV Server", "Deep Server"] {
        assert!(
            status_text.contains(label),
            "Build All status summarizes {label}: {status_text}"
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
    let target = temp.path.join("imported_project");
    let _hooks = TestHooks::set(Some(config), None);

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    import_via_dialog(&mut h, &server, &target, None);
    {
        let open = h.app().open.as_ref().expect("imported project open");
        assert_eq!(open.path, target);
        assert_eq!(
            eostudio_core::project::ordered_target_names(&open.project.manifest.targets),
            vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
        );
    }
    {
        let manifest = fs::read_to_string(target.join("eostudio.toml")).expect("manifest");
        for key in ["client", "vanilla", "eoserv", "deep", "reoserv"] {
            assert!(manifest.contains(&format!("[targets.{key}]")), "{manifest}");
        }
        assert!(!manifest.contains("target_game_version"), "{manifest}");
    }
    open_import_dialog(&mut h);
    add_import_paths(&mut h, std::slice::from_ref(&client_dir));
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    wait_for_import(&mut h, Some(&target));
    h.paint();
    assert_eq!(
        eostudio_core::project::ordered_target_names(
            &h.app().open.as_ref().unwrap().project.manifest.targets
        ),
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );

    h.send(Msg::Menu(MenuMsg::BuildProject));
    h.paint();
    let (all, names) = {
        let dialog = h.app().build_dialog.as_ref().expect("Build dialog opens");
        (dialog.all, dialog.names.clone())
    };
    assert_eq!(
        names,
        vec!["client", "vanilla", "eoserv", "deep", "reoserv"]
    );
    h.click_widget(all);
    h.paint();
    if let Some(yes) = dialog_button(&mut h, "Build Anyway") {
        h.click_widget(yes);
    } else {
        let deadline = Instant::now() + Duration::from_secs(60);
        while dialog_button(&mut h, "Build Anyway").is_none() && Instant::now() < deadline {
            if h.app().build_state.active_token.is_none()
                && h.app()
                    .output_lines
                    .iter()
                    .any(|line| line.contains("Built 5 targets"))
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
                .any(|line| line.contains("Built 5 targets"))
            && app
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport)
    });
    h.paint();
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
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
        };
        h.paint();
        h.paint();

        h.send(Msg::Menu(MenuMsg::NewProject));
        h.paint();
        h.paint();
        if let Some(dialog) = h.app().new_project_dialog.as_ref() {
            let (folder_edit, name_edit, ok) = (dialog.folder_edit, dialog.name_edit, dialog.ok);
            let folder_text = project_dir.to_string_lossy().into_owned();
            set_edit_text(&mut h, folder_edit, &folder_text);
            h.send(Msg::Work(WorkMsg::NewProjectFolder(folder_text)));
            set_edit_text(&mut h, name_edit, "Harbor World");
            h.send(Msg::Work(WorkMsg::NewProjectName(
                "Harbor World".to_owned(),
            )));
            h.paint();
            save_app_screenshot(&mut h, &format!("project-setup-{label}-new-project.png"));
            h.click_widget(ok);
            wait_for_open(&mut h);
            h.paint();
        } else {
            panic!("New Project dialog did not open");
        }

        h.send(Msg::Menu(MenuMsg::ManageTargets));
        h.paint();
        h.paint();
        assert!(h.app().targets_dialog.is_some(), "Targets dialog opens");
        save_app_screenshot(&mut h, &format!("project-setup-{label}-targets.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        assert!(h.app().targets_dialog.is_none(), "Esc closes Targets");

        h.send(Msg::Menu(MenuMsg::BuildProject));
        h.paint();
        h.paint();
        assert!(h.app().build_dialog.is_some(), "Build dialog opens");
        save_app_screenshot(&mut h, &format!("project-setup-{label}-build.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        assert!(h.app().build_dialog.is_none(), "Esc closes Build");
    }
}

#[test]
fn m11_b_settings_dialog_preferences_folders_recent_and_layout_reset() {
    let temp = TempDir::new("m11-b-settings");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    {
        let mut settings = Settings {
            reopen_last_project: false,
            ..Settings::default()
        };
        settings.recent_projects.push("/projects/old".to_owned());
        settings.default_projects_folder = "/projects".to_owned();
        settings.default_import_folder = "/imports".to_owned();
        settings.default_export_folder = "/exports".to_owned();
        settings.save().expect("seed settings");
    }
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();

    // Make a custom layout so reset layout has something to clear.
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Output)));
    h.paint();
    assert!(h.app().settings.dock_layout.is_some());

    h.send(Msg::Menu(MenuMsg::Options));
    h.paint();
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
    h.paint();
    save_app_screenshot(&mut h, "m11-b-settings.png");

    let ok = dialog_button(&mut h, "OK").expect("Options OK button");
    h.click_widget(ok);
    h.paint();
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
    h.paint();
    let browse =
        dialog_button(&mut h, "Browse\u{2026}").or_else(|| dialog_button(&mut h, "Browse…"));
    if let Some(browse) = browse {
        h.click_widget(browse);
        h.paint();
        assert!(
            h.app().folder_pick.is_some(),
            "folder picker opens from Options"
        );
        h.send(Msg::Work(WorkMsg::FolderDialogResult(
            bevel::FolderDialogResult::Cancelled,
        )));
        h.paint();
        assert!(h.app().folder_pick.is_none());
    }
    h.send(Msg::Work(WorkMsg::SettingsResult(ModalResult::Cancel)));
    h.paint();
    assert!(h.app().settings_dialog.is_none());
}

#[test]
fn import_flow_real_server_and_client_conflicts_and_choosing_source() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_flow_real_server_and_client_conflicts: server data missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping import_flow_real_server_and_client_conflicts: client data missing");
        return;
    };
    let temp = TempDir::new("import-flow-conflicts");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    add_import_paths(&mut h, &[server.clone(), client.clone()]);
    {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        for label in ["Items", "NPCs", "Spells", "Classes", "Map 1"] {
            let row = dialog
                .rows
                .iter()
                .find(|row| row.info.label == label)
                .unwrap_or_else(|| panic!("missing row {label}"));
            assert_eq!(row.info.candidates.len(), 2, "{label}");
            assert_eq!(
                row.info.is_conflict(),
                !row.info.identical,
                "{label} is a conflict only when its two sources differ"
            );
            let paths: Vec<&str> = row
                .info
                .candidates
                .iter()
                .map(|candidate| candidate.files[0].source_path.as_str())
                .collect();
            assert!(
                paths
                    .iter()
                    .any(|path| path.starts_with(&server.to_string_lossy().to_string())),
                "{label}: server source present: {paths:?}"
            );
            assert!(
                paths
                    .iter()
                    .any(|path| path.starts_with(&client.to_string_lossy().to_string())),
                "{label}: client source present: {paths:?}"
            );
            let mut expected = 0usize;
            let mut best = row.info.candidates[0].modified.unwrap_or(0);
            for (index, candidate) in row.info.candidates.iter().enumerate().skip(1) {
                let modified = candidate.modified.unwrap_or(0);
                if modified > best {
                    best = modified;
                    expected = index;
                }
            }
            assert_eq!(row.chosen, expected, "{label} defaults to newest source");
        }
    }
    // Relative source paths and identical-copy status are shown in the list.
    {
        let list = h.app().import_dialog.as_ref().unwrap().list;
        let rows = h.ui()[list].len();
        let mut identical_status = false;
        for row in 0..rows {
            let item = h.ui()[list].item(row);
            let source = item.text(1).to_owned();
            if source.ends_with(" file)") || source.ends_with(" files)") {
                // "Other ... Files" rows show the folder and its file count.
                continue;
            }
            if source == "Original server" {
                // The built-in arenas come from no file.
                continue;
            }
            if item.text(3) == "Skipped" {
                // Skipped rows (unknown files, malformed files) have no source choice.
                continue;
            }
            assert!(
                !source.starts_with('/'),
                "source path is relative to its added folder: {source:?}"
            );
            assert!(
                source.starts_with("server/") || source.starts_with("client/"),
                "source path names its added folder: {source:?}"
            );
            let status = item.text(3).to_owned();
            if status == "Ready (2 identical copies)" {
                identical_status = true;
            }
            assert!(
                !status.contains("Conflict, identical"),
                "identical copies are not called a conflict: {status:?}"
            );
        }
        assert!(
            identical_status,
            "identical sources show the identical-copy status"
        );
    }
    let items_row = import_row_index(&h, "Items");
    select_import_row(&mut h, items_row);
    let (chosen_before, candidates, identical, detail, source_combo) = {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        let row = &dialog.rows[items_row];
        (
            row.chosen,
            row.info.candidates.len(),
            row.info.identical,
            dialog.detail,
            dialog.source_combo,
        )
    };
    assert!(candidates >= 2);
    let other = (chosen_before + 1) % candidates;
    h.send(Msg::Work(WorkMsg::ImportSourceChoice(other)));
    h.paint();
    assert_eq!(
        h.app().import_dialog.as_ref().unwrap().rows[items_row].chosen,
        other,
        "choosing another source updates the row"
    );
    assert_eq!(
        h.ui()[source_combo].selected(),
        Some(other),
        "source combo follows the choice"
    );
    let detail_caption = h.ui()[detail].caption().to_owned();
    if identical {
        assert!(
            detail_caption.contains("byte-identical"),
            "identical conflict note: {detail_caption}"
        );
    } else {
        assert!(
            detail_caption.contains("Choose the source"),
            "conflict detail: {detail_caption}"
        );
    }
    // Include check box toggles the row off and back on.
    h.send(Msg::Work(WorkMsg::ImportToggleInclude(items_row, false)));
    h.paint();
    assert!(!h.app().import_dialog.as_ref().unwrap().rows[items_row].include);
    h.send(Msg::Work(WorkMsg::ImportToggleInclude(items_row, true)));
    h.paint();
    assert!(h.app().import_dialog.as_ref().unwrap().rows[items_row].include);
    save_app_screenshot(&mut h, "import-flow-conflicts.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
    assert!(h.app().import_dialog.is_none());
}

#[test]
fn import_flow_screenshots_empty_mixed_and_conflicts_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_flow_screenshots: server data missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping import_flow_screenshots: client data missing");
        return;
    };
    let temp = TempDir::new("import-flow-shots");
    let unknown = temp.path.join("notes.txt");
    fs::write(&unknown, b"not a game data file\r\n").expect("write unknown file");
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let config = temp.path.join(format!("config-{label}"));
        fs::create_dir_all(&config).expect("create config dir");
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let main_form = h.app().form;
        {
            let __r = h.ui().form_rect(main_form).unwrap_or_default();
            h.ui()
                .set_form_bounds(main_form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.paint();

        open_import_dialog(&mut h);
        save_app_screenshot(&mut h, &format!("import-flow-{label}-empty.png"));
        set_import_target(
            &mut h,
            &temp.path.join(format!("mixed-{label}")),
            Some("Mixed Import"),
        );
        add_import_paths(
            &mut h,
            &[
                server.join("pub/dat001.eif"),
                server.join("maps/00005.emf"),
                client.join("data/dat001.edf"),
                client.join("help/FAQ.ehf"),
                client.join("config/setup.ini"),
                unknown.clone(),
            ],
        );
        select_import_row(&mut h, 0);
        save_app_screenshot(&mut h, &format!("import-flow-{label}-mixed.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        assert!(h.app().import_dialog.is_none());

        open_import_dialog(&mut h);
        set_import_target(
            &mut h,
            &temp.path.join(format!("conflicts-{label}")),
            Some("Conflict Import"),
        );
        add_import_paths(&mut h, &[server.clone(), client.clone()]);
        let items_row = import_row_index(&h, "Items");
        select_import_row(&mut h, items_row);
        save_app_screenshot(&mut h, &format!("import-flow-{label}-conflicts.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        assert!(h.app().import_dialog.is_none());
        drop(h);
        drop(_hooks);
    }
}

#[test]
fn import_flow_open_project_keep_or_replace_existing_data() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_flow_open_project: server data missing");
        return;
    };
    let temp = TempDir::new("import-flow-open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    real_import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
    open_import_dialog(&mut h);
    assert!(h.app().import_dialog.as_ref().unwrap().project_open);
    add_import_paths(&mut h, &[server.join("pub/dat001.eif")]);
    let row_index = import_row_index(&h, "Items");
    {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        let ok = dialog.ok;
        let status_label = dialog.status_label;
        let row = &dialog.rows[row_index];
        assert!(row.exists_in_project, "open project already has Items");
        assert!(
            !row.replace_existing,
            "keeps the project version by default"
        );
        assert!(!row.selected(), "kept project data is not imported");
        assert!(!h.ui()[ok].is_enabled());
        let status = h.ui()[status_label].caption().to_owned();
        assert!(
            status.contains("Nothing to import"),
            "keep-only status explains why: {status}"
        );
    }
    select_import_row(&mut h, row_index);
    let (keep, replace, ok) = {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        (dialog.keep_radio, dialog.replace_radio, dialog.ok)
    };
    let keep_caption = h.ui()[keep].caption().replace('&', "");
    let replace_caption = h.ui()[replace].caption().replace('&', "");
    assert_eq!(keep_caption, "Keep Project Version");
    assert!(
        replace_caption.starts_with("Replace with "),
        "replace names the file: {replace_caption}"
    );
    assert!(replace_caption.contains("dat001.eif"), "{replace_caption}");
    assert!(h.ui()[keep].is_visible());
    assert!(h.ui()[replace].is_visible());
    h.send(Msg::Work(WorkMsg::ImportExisting(true)));
    h.paint();
    assert!(h.app().import_dialog.as_ref().unwrap().rows[row_index].replace_existing);
    assert!(h.ui()[ok].is_enabled());
    save_app_screenshot(&mut h, "import-flow-open-project.png");
    h.click_widget(ok);
    wait_for_import(&mut h, Some(&project_dir));
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(open.path, project_dir);
    assert_eq!(open.project.tables["items"].len(), 490);
    let output = h.app().output_lines.join("\n");
    assert!(output.contains("reloaded it from disk"), "{output}");
    assert!(
        output.contains("replaced"),
        "conflict counts in Output: {output}"
    );
    h.paint();
}

#[test]
fn import_flow_overwrite_into_open_project_is_one_undo_step() {
    let temp = TempDir::new("import-overwrite-undo");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");

    let mut project = Project::from_preset("0.3.x", "Undo Import").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();

    let blank = |name: &str, graphic: i64| {
        let mut record = eostudio_core::record::refs_to_ids(
            &eostudio_core::record::default_record(&schema),
            &schema,
            &|_, _| None,
        )
        .expect("blank refs");
        record.insert(
            "name".into(),
            eostudio_core::record::Value::Str(name.to_owned()),
        );
        record.insert(
            "graphic_id".into(),
            eostudio_core::record::Value::Int(graphic),
        );
        record
    };
    let original_key = Key::new("original").unwrap();
    let other_key = Key::new("other").unwrap();
    project.insert_record("items", original_key.clone(), blank("Original", 1));
    project.insert_record("items", other_key.clone(), blank("Other", 2));
    project
        .lock
        .insert_if_missing("items", original_key.clone(), 1)
        .unwrap();
    project
        .lock
        .insert_if_missing("items", other_key.clone(), 2)
        .unwrap();
    project.mark_lock_dirty();
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");

    // A source file that changes one record, renames another to the same name,
    // and adds a new record.
    let source_dir = temp.path.join("source");
    fs::create_dir_all(source_dir.join("pub")).expect("source pub dir");
    let header = eostudio_formats::codec::Header {
        magic: Some("EIF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(0),
    };
    let source_bytes = eostudio_formats::codec::encode(
        &schema,
        "vanilla",
        &header,
        &[
            blank("Original", 9),
            blank("Original", 10),
            blank("Added", 11),
        ],
    )
    .expect("encode source items");
    fs::write(source_dir.join("pub/dat001.eif"), source_bytes).expect("write source items");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
    let before = (*h.app().open.as_ref().unwrap().project).clone();

    open_import_dialog(&mut h);
    add_import_paths(&mut h, &[source_dir.join("pub/dat001.eif")]);
    let row = import_row_index(&h, "Items");
    select_import_row(&mut h, row);
    h.send(Msg::Work(WorkMsg::ImportExisting(true)));
    h.paint();
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    wait_for_import(&mut h, Some(&project_dir));

    {
        let open = h.app().open.as_ref().unwrap();
        let items = &open.project.tables["items"];
        assert_eq!(items[&original_key]["graphic_id"], Value::Int(9));
        assert_eq!(items[&other_key]["name"], Value::Str("Original".into()));
        assert_eq!(items[&other_key]["graphic_id"], Value::Int(10));
        let added = Key::new("added").unwrap();
        assert_eq!(items[&added]["graphic_id"], Value::Int(11));
        assert_eq!(
            open.project.lock.table("items").unwrap().id_of(&added),
            Some(3)
        );
    }

    // Undo restores the whole project before the import.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    {
        let restored = &h.app().open.as_ref().unwrap().project;
        assert_eq!(restored.tables, before.tables);
        assert_eq!(restored.attached, before.attached);
        assert_eq!(restored.map_documents, before.map_documents);
        assert_eq!(restored.quests, before.quests);
        assert_eq!(restored.lock, before.lock);
        assert_eq!(restored.manifest, before.manifest);
        assert_eq!(restored.formulas, before.formulas);
        assert_eq!(restored.client_files, before.client_files);
        assert_eq!(restored.legacy_passthrough, before.legacy_passthrough);
    }
    // Redo puts the import back as one step.
    h.send(Msg::Menu(MenuMsg::Redo));
    h.paint();
    {
        let redone = &h.app().open.as_ref().unwrap().project;
        let added = Key::new("added").unwrap();
        assert_eq!(redone.tables["items"][&added]["graphic_id"], Value::Int(11));
    }
}

#[test]
fn import_flow_unrecognised_files_are_reported_once() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping import_flow_unrecognized: test data missing");
        return;
    };
    let temp = TempDir::new("import-flow-unknown");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let junk = temp.path.join("notes.bin");
    fs::write(&junk, [1u8, 2, 3, 4]).expect("write junk");
    let bad_dir = temp.path.join("bad_pub");
    fs::create_dir_all(bad_dir.join("pub")).expect("create bad pub dir");
    let bad_pub = bad_dir.join("pub/dat001.eif");
    fs::write(&bad_pub, [0u8, 1, 2, 3, 4, 5]).expect("write bad pub");
    let target = temp.path.join("new_project");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    set_import_target(&mut h, &target, Some("Unknown Test"));
    add_import_paths(&mut h, &[junk.clone(), bad_dir.clone()]);
    {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        let not_imported = dialog
            .rows
            .iter()
            .find(|row| row.info.label.starts_with("1 file was not imported"))
            .expect("not imported row");
        assert!(
            not_imported.info.tooltip(0).contains("notes.bin"),
            "detail names the file: {}",
            not_imported.info.tooltip(0)
        );
        assert!(!not_imported.info.selectable());
        let bad = dialog
            .rows
            .iter()
            .find(|row| row.info.label == "dat001.eif")
            .expect("malformed pub row");
        assert_eq!(bad.info.format_label(0), "Not recognized");
        assert!(
            bad.info.tooltip(0).contains("dat001.eif") && bad.info.tooltip(0).contains("offset"),
            "malformed pub tooltip names file and offset: {}",
            bad.info.tooltip(0)
        );
        let ok = dialog.ok;
        assert!(!h.ui()[ok].is_enabled());
    }
    add_import_paths(&mut h, &[server.join("pub/dat001.eif")]);
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    assert!(h.ui()[ok].is_enabled(), "a recognized file enables Import");
    h.click_widget(ok);
    wait_for_import(&mut h, Some(&target));
    let open = h.app().open.as_ref().unwrap();
    assert!(
        !open
            .project
            .tables
            .get("items")
            .is_none_or(|items| items.is_empty())
    );
    assert!(
        open.project
            .legacy_passthrough
            .iter()
            .all(|path| !path.contains("notes.bin")),
        "unrecognized file is not stored"
    );
    let loss = open_loss_doc(&h);
    let note_count = loss
        .content
        .notes
        .iter()
        .filter(|note| {
            note.contains("1 file was not imported because EO Studio doesn't edit them.")
        })
        .count();
    assert_eq!(
        note_count, 1,
        "the number is reported once: {:?}",
        loss.content.notes
    );
    h.paint();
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
        {
            let __r = h.ui().form_rect(main_form).unwrap_or_default();
            h.ui()
                .set_form_bounds(main_form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.paint();

        let shot = |h: &mut Harness<App>, name: &str| {
            save_app_screenshot(h, &format!("ux-dialogs-{label}-{name}.png"));
        };

        // New Project, Import and Open Project before any project is open.
        h.send(Msg::Menu(MenuMsg::NewProject));
        h.paint();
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
            h.paint();
            shot(&mut h, "new-project-validation");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            h.paint();
        }
        h.send(Msg::Menu(MenuMsg::ImportProject));
        h.paint();
        if let Some(dialog) = h.app().import_dialog.as_ref() {
            let target_edit = dialog.target_edit;
            let target = temp.path.join("import_target");
            set_edit_text(&mut h, target_edit, &target.to_string_lossy());
            h.send(Msg::Work(WorkMsg::ImportProjectFolder(
                target.to_string_lossy().into_owned(),
            )));
            h.ui()[target_edit].set_selection(0, 0);
            h.paint();
        }
        shot(&mut h, "import");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        h.send(Msg::Menu(MenuMsg::OpenProject));
        h.paint();
        shot(&mut h, "open-project");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        // Open the imported project (not a git repository).
        h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
        wait_for_open(&mut h);
        let git_panel = h.app().git_panel;
        h.ui().activate_panel(git_panel);
        h.paint();
        h.paint();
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
        h.paint();
        shot(&mut h, "delete-dialog");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::RenameKey,
            node_key: format!("record:items:{item_key}"),
        }));
        h.paint();
        shot(&mut h, "rename-dialog");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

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
            h.paint();
            shot(&mut h, name);
            h.press_key(InputKey::Escape, Modifiers::NONE);
            h.paint();
        }

        // Schema update from preset.
        h.send(Msg::Menu(MenuMsg::UpdateSchemas));
        h.paint();
        h.send(Msg::Work(WorkMsg::SchemaUpdatePreset(0)));
        h.paint();
        shot(&mut h, "schema-update");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        // Manage Targets, Build dialog and validation prompt (five defaults).
        h.send(Msg::Menu(MenuMsg::ManageTargets));
        h.paint();
        shot(&mut h, "targets");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        h.send(Msg::Menu(MenuMsg::BuildProject));
        h.paint();
        shot(&mut h, "build");
        if let Some(build) = h.app().build_dialog.as_ref().map(|dialog| dialog.ok) {
            h.click_widget(build);
            h.paint();
            let deadline = Instant::now() + Duration::from_secs(60);
            while dialog_button(&mut h, "Build Anyway").is_none() && Instant::now() < deadline {
                let _ = h.wait_for_message(Duration::from_millis(50));
            }
            h.paint();
            shot(&mut h, "build-blocked");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            h.paint();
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
            h.ui()[list].set_selected(Some(0));
            h.send(Msg::Work(WorkMsg::LossSelect(0)));
        }
        h.paint();
        h.paint();
        shot(&mut h, "loss-report");

        // Options dialog.
        h.send(Msg::Menu(MenuMsg::Options));
        h.paint();
        shot(&mut h, "settings");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        // Unsaved document, Close Project and Exit prompts.
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: item_key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        h.paint();
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: "Unsaved Item".to_owned(),
            coalesce: false,
        }));
        h.paint();
        h.press_key(InputKey::F(4), command_modifiers());
        h.paint();
        shot(&mut h, "unsaved-document");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        h.send(Msg::Menu(MenuMsg::CloseProject));
        h.paint();
        shot(&mut h, "unsaved-close-project");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        h.send(Msg::Menu(MenuMsg::Exit));
        h.paint();
        shot(&mut h, "unsaved-exit");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
    }
}

fn format_export_index() -> usize {
    // EOSERV / etheos export (ExportFormat::ALL order: Vanilla, Client, Eoserv, Deep, REOSERV).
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
    h.paint();

    // New record through the tree creates and opens an item document.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    h.paint();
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
    h.paint();

    // Delete dialog: Enter is the safe default (Cancel), not Delete.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: format!("record:items:{key}"),
    }));
    h.paint();
    assert!(h.app().delete_dialog.is_some(), "delete dialog opens");
    assert!(h.find::<Button<Msg>>("Delete").is_some());
    assert!(h.find::<Button<Msg>>("Cancel").is_some());
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.paint();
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
    h.paint();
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
    h.paint();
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
    h.paint();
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
    h.paint();
    assert!(h.app().open.is_some(), "Escape keeps the app open");

    // Don't Save closes the project without saving the dirty document.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    h.paint();
    h.press_key(InputKey::Char('n'), Modifiers::NONE);
    h.paint();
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
    h.paint();
    h.send(Msg::Menu(MenuMsg::NewProject));
    h.paint();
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
        h.ui()[validation]
            .caption()
            .contains("Choose a folder and name"),
        "guidance before the user types: {}",
        h.ui()[validation].caption()
    );
    assert!(
        !h.ui()[validation].caption().contains("available"),
        "no validation message before the user types: {}",
        h.ui()[validation].caption()
    );

    set_edit_text(&mut h, folder_edit, &non_empty.to_string_lossy());
    h.send(Msg::Work(WorkMsg::NewProjectFolder(
        non_empty.to_string_lossy().into_owned(),
    )));
    h.paint();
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
    h.paint();
    assert!(
        h.ui()[validation].caption().contains("project name"),
        "{}",
        h.ui()[validation].caption()
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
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
    h.paint();
    h.send(Msg::Menu(MenuMsg::ImportProject));
    h.paint();
    let (ok, status) = {
        let dialog = h.app().import_dialog.as_ref().expect("Import opens");
        (dialog.ok, dialog.status_label)
    };
    let captions: Vec<String> = h
        .widgets::<bevel::RadioButton<Msg>>()
        .into_iter()
        .map(|button| h.ui()[button].caption().replace('&', ""))
        .collect();
    assert!(
        !captions
            .iter()
            .any(|caption| caption.contains("Skip (keep existing)")),
        "old Skip radio is gone: {captions:?}"
    );
    assert!(
        !captions
            .iter()
            .any(|caption| caption.contains("Overwrite (replace existing)")),
        "old Overwrite radio is gone: {captions:?}"
    );
    let mut button_captions: Vec<String> = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .map(|button| h.ui()[button].caption().replace('&', ""))
        .collect();
    button_captions.sort();
    for expected in [
        "Add Files\u{2026}",
        "Add Folder\u{2026}",
        "Import",
        "Cancel",
    ] {
        assert!(
            button_captions.iter().any(|caption| caption == expected),
            "Import dialog has {expected}: {button_captions:?}"
        );
    }
    // A missing folder is reported as a plain message naming the file.
    let missing = temp.path.join("does_not_exist");
    set_import_target(&mut h, &temp.path.join("new_project"), Some("New Project"));
    add_import_paths(&mut h, std::slice::from_ref(&missing));
    assert!(!h.ui()[ok].is_enabled());
    let caption = h.ui()[status].caption().to_owned();
    assert!(
        caption.contains("Could not read") && caption.contains("does_not_exist"),
        "missing path message names it: {caption}"
    );
    // A real source folder adds data sets and enables Import.
    let source = temp.path.join("source");
    fs::create_dir_all(source.join("pub")).expect("create source dir");
    fs::write(source.join("pub/dat001.eif"), b"EIF\x01\0\0\0\0\0\0\0").expect("write pub");
    add_import_paths(&mut h, std::slice::from_ref(&source));
    let dialog = h.app().import_dialog.as_ref().expect("Import open");
    assert!(
        dialog.rows.iter().any(|row| row.info.label == "dat001.eif"),
        "malformed pub is listed and skipped"
    );
    // Add a recognised file so the row list has a selectable data set.
    if let Some(server) = eostudio_testdata::server() {
        add_import_paths(&mut h, &[server.join("pub/dat001.eif")]);
    }
    let (ok, status, target_edit) = {
        let dialog = h.app().import_dialog.as_ref().unwrap();
        (dialog.ok, dialog.status_label, dialog.target_edit)
    };
    let _ = h.ui()[target_edit].is_visible();
    if h.app()
        .import_dialog
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .any(|row| row.info.selectable())
    {
        assert!(h.ui()[ok].is_enabled());
        assert!(
            h.ui()[status].caption().contains("data set"),
            "{}",
            h.ui()[status].caption()
        );
    }
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();

    // Build dialog is compact and explains IDs in plain words.
    drop(h);
    let project_dir = new_empty_project(&temp, "project");
    let _hooks = TestHooks::set(Some(temp.path.join("config2")), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
    h.send(Msg::Menu(MenuMsg::BuildProject));
    h.paint();
    let (form, list, summary, ok) = {
        let dialog = h.app().build_dialog.as_ref().expect("Build dialog opens");
        (dialog.form, dialog.list, dialog.summary, dialog.ok)
    };
    assert!(
        h.form_rect(form).is_some_and(|rect| rect.height < 330),
        "Build dialog is compact for the five default targets"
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
    h.paint();
    h.send(Msg::Menu(MenuMsg::Options));
    h.paint();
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
    h.paint();
    let layout_label = h.app().settings_dialog.as_ref().unwrap().layout_label;
    let caption = h.ui()[layout_label].caption().to_owned();
    assert!(
        caption.contains("pending") && !caption.contains("when you click OK"),
        "reset wording: {caption}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
}

#[test]
fn r5_build_and_targets_dialogs_show_all_targets_without_scrolling() {
    let temp = TempDir::new("r5-build-targets-rows");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let project_dir = new_empty_project(&temp, "project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    maximize_main_form(&mut h);
    wait_for_open(&mut h);
    h.paint();

    let check_list = |h: &mut Harness<App>,
                      label: &str,
                      list: Handle<bevel::ListView<Msg>>,
                      expected: usize| {
        h.paint();
        let rect = h.widget_rect(list).expect("dialog list visible");
        let row_h = h.ui()[list].fixed_row_height().unwrap_or(18);
        let header = h.ui().theme_metrics().header_height;
        let visible = ((rect.height - header).max(0)) / row_h.max(1);
        assert!(
            visible >= i32::try_from(expected).unwrap_or(i32::MAX),
            "{label}: all {expected} targets fit without scrolling (visible {visible}, row {row_h}, list {rect:?})"
        );
        let widths: Vec<i32> = h.ui()[list]
            .columns()
            .iter()
            .map(|column| column.width())
            .collect();
        assert!(
            widths.iter().sum::<i32>() <= rect.width - 4,
            "{label}: columns fit the list without a horizontal scrollbar: {widths:?} in {rect:?}"
        );
    };

    h.send(Msg::Menu(MenuMsg::BuildProject));
    h.paint();
    let build = h.app().build_dialog.as_ref().expect("Build dialog opens");
    let (build_list, build_count) = (build.list, build.targets.len());
    assert_eq!(build_count, 5, "a new project has five build targets");
    check_list(&mut h, "Build", build_list, build_count);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();

    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let targets = h
        .app()
        .targets_dialog
        .as_ref()
        .expect("Manage Targets dialog opens");
    let (targets_list, targets_count) = (targets.list, targets.names.len());
    assert_eq!(targets_count, 5, "a new project has five targets");
    check_list(&mut h, "Manage Targets", targets_list, targets_count);
    h.press_key(InputKey::Escape, Modifiers::NONE);
}

#[test]
fn w3_targets_client_hides_sql_migrations_and_matches_id_wording() {
    let temp = TempDir::new("w3-targets");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let project_dir = new_empty_project(&temp, "project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();

    h.send(Msg::Menu(MenuMsg::ManageTargets));
    h.paint();
    let (form, list, names, id_policy_combo, server_schema_combo, sqlite, mysql, validation) = {
        let dialog = h
            .app()
            .targets_dialog
            .as_ref()
            .expect("Targets dialog opens");
        (
            dialog.form,
            dialog.list,
            dialog.names.clone(),
            dialog.id_policy_combo,
            dialog.server_schema_combo,
            dialog.sqlite_check,
            dialog.mysql_check,
            dialog.validation,
        )
    };
    assert_eq!(
        h.ui().form_caption(form),
        Some("Manage Targets"),
        "dialog title matches the menu item"
    );
    let mut visible_labels = Vec::new();
    for label in h.widgets::<Label>() {
        if h.widget_rect(label).is_some() {
            visible_labels.push(h.ui()[label].caption().to_owned());
        }
    }
    assert!(
        visible_labels
            .iter()
            .all(|caption| !caption.contains("project.schema")
                && !caption.contains("saved when you choose OK")),
        "plain intro without the file name or footnote: {visible_labels:?}"
    );

    // The Client target has no database: migration controls are disabled.
    let client_row = names
        .iter()
        .position(|name| name == "client")
        .expect("client target");
    h.send(Msg::Work(WorkMsg::TargetsSelect(client_row)));
    h.paint();
    assert!(!h.ui()[server_schema_combo].is_enabled());
    assert!(!h.ui()[sqlite].is_enabled());
    assert!(!h.ui()[mysql].is_enabled());
    assert!(
        h.ui()[validation]
            .caption()
            .contains("Client builds have no database"),
        "client note: {}",
        h.ui()[validation].caption()
    );

    // A server target enables the migration controls.
    let deep_row = names
        .iter()
        .position(|name| name == "deep")
        .expect("deep target");
    h.send(Msg::Work(WorkMsg::TargetsSelect(deep_row)));
    h.paint();
    assert!(h.ui()[server_schema_combo].is_enabled());
    assert!(h.ui()[sqlite].is_enabled());
    assert!(h.ui()[mysql].is_enabled());

    // The list and the combo use the same wording for File IDs.
    for (row, expected) in [
        (0usize, "Keep existing IDs (stable)"),
        (1usize, "Renumber in key order (compact)"),
    ] {
        set_combo(&mut h, id_policy_combo, row);
        h.send(Msg::Work(WorkMsg::TargetsIdPolicy(row)));
        h.paint();
        assert_eq!(h.ui()[id_policy_combo].text(), expected);
        let item = h.ui()[list].item(deep_row);
        assert_eq!(
            item.text(2),
            expected,
            "the File IDs column matches the combo wording"
        );
    }
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
}

#[test]
fn w3_new_project_uses_game_version_and_plain_git_caption() {
    let temp = TempDir::new("w3-new-project");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    h.send(Msg::Menu(MenuMsg::NewProject));
    h.paint();
    let dialog = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project opens");
    let (preset_combo, git_check, validation) =
        (dialog.preset_combo, dialog.git_check, dialog.validation);
    let mut visible_names = Vec::new();
    for label in h.widgets::<Label>() {
        if h.widget_rect(label).is_some()
            && let Some(access) = h.accessible(label)
        {
            visible_names.push(access.name);
        }
    }
    assert!(
        visible_names
            .iter()
            .any(|name| name.contains("Game Version")),
        "the preset field is labeled Game Version: {visible_names:?}"
    );
    assert!(
        visible_names
            .iter()
            .all(|name| !name.contains("Preset:") && !name.contains("ID-lock")),
        "no Preset or ID-lock jargon in labels: {visible_names:?}"
    );
    assert_eq!(
        h.ui()[git_check].caption().replace('&', ""),
        "Track Changes with Git"
    );
    assert_eq!(
        h.ui()[git_check].hint(),
        "Creates a Git repository, so you can see and undo changes.",
        "the Git tooltip is one plain line"
    );
    assert_eq!(h.ui()[preset_combo].text(), "EO 0.3.x (default)");
    assert!(
        !h.ui()[validation].caption().contains("available"),
        "no validation message before typing: {}",
        h.ui()[validation].caption()
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
}

#[test]
#[ignore = "W3 dialog screenshot tour (writes w3-dialogs-*.png to target/review; run with --ignored)"]
fn w3_dialogs_screenshot_tour() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w3_dialogs_screenshot_tour: server test data is missing");
        return;
    };
    let client = eostudio_testdata::client();
    let temp = TempDir::new("w3-dialogs-shots");
    for (width, height, label) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let project_dir = temp.path.join(format!("project-{label}"));
        import_test_project(&server, &project_dir);
        let config = temp.path.join(format!("config-{label}"));
        fs::create_dir_all(&config).expect("create config dir");
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let main_form = h.app().form;
        {
            let __r = h.ui().form_rect(main_form).unwrap_or_default();
            h.ui()
                .set_form_bounds(main_form, __r.x, __r.y, width as i32, height as i32)
        };
        h.paint();
        h.paint();
        let shot = |h: &mut Harness<App>, name: &str| {
            save_app_screenshot(h, &format!("w3-dialogs-{label}-{name}.png"));
        };

        // New Project.
        h.send(Msg::Menu(MenuMsg::NewProject));
        h.paint();
        shot(&mut h, "new-project");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        // Import dialog with relative source paths.
        h.send(Msg::Menu(MenuMsg::ImportProject));
        h.paint();
        {
            let target = temp.path.join(format!("import-{label}"));
            set_import_target(&mut h, &target, Some("Imported World"));
            let mut paths = vec![server.clone()];
            if let Some(client) = client.as_ref() {
                paths.push(client.clone());
            }
            add_import_paths(&mut h, &paths);
            if let Ok(row) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                import_row_index(&h, "Items")
            })) {
                select_import_row(&mut h, row);
            }
            h.paint();
            h.paint();
            shot(&mut h, "import");
        }
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        // Open the project and capture the report and confirmation dialogs.
        h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
        wait_for_open(&mut h);
        h.paint();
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
            .expect("referenced item");

        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::Delete,
            node_key: format!("record:items:{item_key}"),
        }));
        h.paint();
        shot(&mut h, "delete");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::RenameKey,
            node_key: format!("record:items:{item_key}"),
        }));
        h.paint();
        shot(&mut h, "rename-key");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::New,
            node_key: "table:maps".to_owned(),
        }));
        h.paint();
        shot(&mut h, "new-map");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        h.send(Msg::Tree(TreeMsg::ContextAction {
            action: TreeAction::New,
            node_key: "table:help".to_owned(),
        }));
        h.paint();
        shot(&mut h, "new-help");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        h.send(Msg::Menu(MenuMsg::ManageTargets));
        h.paint();
        if let Some(row) = h
            .app()
            .targets_dialog
            .as_ref()
            .and_then(|dialog| dialog.names.iter().position(|name| name == "client"))
        {
            h.send(Msg::Work(WorkMsg::TargetsSelect(row)));
            h.paint();
        }
        shot(&mut h, "targets");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        h.send(Msg::Menu(MenuMsg::UpdateSchemas));
        h.paint();
        h.send(Msg::Work(WorkMsg::SchemaUpdatePreset(0)));
        h.paint();
        h.paint();
        shot(&mut h, "schema-update");
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();

        let out_dir = temp.path.join(format!("out-{label}"));
        export_via_dialog(&mut h, format_export_index(), &out_dir, None);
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
            h.ui()[list].set_selected(Some(0));
            h.send(Msg::Work(WorkMsg::LossSelect(0)));
        }
        h.paint();
        h.paint();
        shot(&mut h, "loss-report");
    }
}

fn first_named_record(project: &eostudio_core::project::Project) -> (String, Key, String) {
    for (table, records) in &project.tables {
        let Some(schema) = project.schema(table) else {
            continue;
        };
        let Some(name_field) = schema
            .fields
            .iter()
            .find(|field| field.role(&eostudio_core::schema::Role::Name))
        else {
            continue;
        };
        for (key, record) in records {
            if let Some(Value::Str(name)) = record.get(&name_field.name)
                && !name.is_empty()
            {
                return (table.clone(), key.clone(), name.clone());
            }
        }
    }
    panic!("test project has a named record");
}

fn record_doc(table: &str, key: &Key) -> DocKey {
    DocKey::Record {
        table: table.to_owned(),
        key: key.clone(),
    }
}

fn open_record_for_edit(h: &mut Harness<App>, doc: &DocKey) {
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.paint();
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| &document.key == doc),
        "record document opens"
    );
}

fn edit_record_name(h: &mut Harness<App>, doc: &DocKey, name: &str) {
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: name.to_owned(),
        coalesce: false,
    }));
    h.paint();
}

#[test]
fn r2_files_edit_during_build_is_kept_and_build_does_not_save_unsaved_edits() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2_files_edit_during_build: server data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r2_files_edit_during_build: client data is missing");
        return;
    };
    let temp = TempDir::new("r2-files-build-edit");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();

    let project = h.app().open.as_ref().unwrap().project.clone();
    let (table, key, original) = first_named_record(&project);
    let doc = record_doc(&table, &key);
    open_record_for_edit(&mut h, &doc);
    let path = project_dir.join(format!("{table}/{key}.toml"));

    // An unsaved edit made before the build must not be saved by the build,
    // and edits made while it runs must survive the merge.
    edit_record_name(&mut h, &doc, "Unsaved Before Build");
    assert!(
        !fs::read_to_string(&path)
            .expect("record file")
            .contains("Unsaved Before Build"),
        "edit is unsaved before build"
    );
    h.send(Msg::Menu(MenuMsg::BuildAll));
    h.paint();
    let yes = wait_for_visible_button(&mut h, "Build Anyway");
    h.click_widget(yes);
    h.paint();
    assert!(
        h.app().build_state.active_token.is_some(),
        "build starts in the background"
    );
    edit_record_name(&mut h, &doc, "Edited During Build");
    assert!(
        h.app().build_state.active_token.is_some(),
        "build is still running while the edit arrives"
    );
    wait_until(&mut h, "build all after edits to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built 5 targets"))
    });
    h.paint();
    let item_name = |h: &Harness<App>| {
        let open = h.app().open.as_ref().expect("open project");
        let record = &open.project.tables[&table][&key];
        match record.get("name") {
            Some(Value::Str(name)) => name.clone(),
            other => panic!("name: {other:?}"),
        }
    };
    assert_eq!(
        item_name(&h),
        "Edited During Build",
        "build merge does not replace the live project with its clone"
    );
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .expect("document still open");
    assert!(document.dirty, "edit remains unsaved and dirty");
    let disk = fs::read_to_string(&path).expect("record file");
    assert!(
        disk.contains(&original),
        "build did not write unsaved edits to disk: {disk}"
    );
    assert!(!disk.contains("Unsaved Before Build"));
    let _ = original;
}

#[test]
fn r2_files_save_during_build_is_not_overwritten_by_build() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2_files_save_during_build: server data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r2_files_save_during_build: client data is missing");
        return;
    };
    let temp = TempDir::new("r2-files-build-save");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();

    let project = h.app().open.as_ref().unwrap().project.clone();
    let (table, key, _original) = first_named_record(&project);
    let doc = record_doc(&table, &key);
    open_record_for_edit(&mut h, &doc);
    let path = project_dir.join(format!("{table}/{key}.toml"));

    h.send(Msg::Menu(MenuMsg::BuildAll));
    h.paint();
    let yes = wait_for_visible_button(&mut h, "Build Anyway");
    h.click_widget(yes);
    h.paint();
    edit_record_name(&mut h, &doc, "Saved During Build");
    h.send(Msg::Menu(MenuMsg::Save));
    h.paint();
    assert!(
        fs::read_to_string(&path)
            .expect("record file")
            .contains("Saved During Build"),
        "Ctrl+S wrote the saved edit during the build"
    );
    wait_until(&mut h, "build all after save to finish", |app| {
        app.build_state.active_token.is_none()
            && app
                .output_lines
                .iter()
                .any(|line| line.contains("Built 5 targets"))
    });
    h.paint();
    let open = h.app().open.as_ref().expect("project still open");
    let record = &open.project.tables[&table][&key];
    assert_eq!(
        record.get("name"),
        Some(&Value::Str("Saved During Build".to_owned())),
        "the build result does not revert the saved edit in memory"
    );
    let disk = fs::read_to_string(&path).expect("record file");
    assert!(
        disk.contains("Saved During Build"),
        "the build did not overwrite the file saved during the run: {disk}"
    );
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .expect("document still open");
    assert!(
        !document.dirty,
        "saved document stays clean after build merge"
    );
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
}

#[test]
fn r2_files_switch_project_during_build_drops_the_result() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2_files_switch_project_during_build: server data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r2_files_switch_project_during_build: client data is missing");
        return;
    };
    let temp = TempDir::new("r2-files-build-switch");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let other_dir = temp.path.join("other_project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client, &project_dir);
    {
        let mut other = Project::from_preset("0.3.x", "Other Project").unwrap();
        let schema = other.schema("items").unwrap().clone();
        let mut record = eostudio_core::project::blank_record(&schema);
        record.insert("name".into(), Value::Str("Other Sword".to_owned()));
        other.insert_record("items", Key::new("other_sword").unwrap(), record);
        other
            .save(&NativeFs, &other_dir.to_string_lossy())
            .expect("save other project");
    }
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
    let _open = h.app().open.as_ref().unwrap().project.clone();
    h.send(Msg::Menu(MenuMsg::BuildAll));
    h.paint();
    assert!(h.app().build_state.active_token.is_some());
    h.send(Msg::Menu(MenuMsg::OpenRecent(other_dir.clone())));
    wait_until(&mut h, "other project to open", |app| {
        app.open.as_ref().is_some_and(|open| open.path == other_dir)
    });
    // Drop any messages from the old build and verify it is ignored.
    for _ in 0..20 {
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
    h.paint();
    let open = h.app().open.as_ref().expect("other project open");
    assert_eq!(open.path, other_dir);
    assert_eq!(open.project.manifest.name, "Other Project");
    assert!(
        open.project
            .tables
            .get("items")
            .is_some_and(|items| items.contains_key(&Key::new("other_sword").unwrap())),
        "the new project still has its own data"
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::LossReport),
        "the old build result was dropped instead of opening a report in the new project"
    );
    assert!(
        h.app()
            .output_lines
            .iter()
            .all(|line| !line.contains("Built 5 targets")),
        "old build completion is ignored after the switch"
    );
}

#[test]
fn r2_files_cancel_export_leaves_no_partial_output() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2_files_cancel_export: server data is missing");
        return;
    };
    let Some(client) = eostudio_testdata::client() else {
        eprintln!("skipping r2_files_cancel_export: client data is missing");
        return;
    };
    let temp = TempDir::new("r2-files-export-cancel");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    let out_dir = temp.path.join("out_canceled");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();

    h.send(Msg::Menu(MenuMsg::ExportProject(1)));
    h.paint();
    let (output_edit, ok) = {
        let dialog = h.app().export_dialog.as_ref().expect("export dialog");
        (dialog.output_edit, dialog.ok)
    };
    h.ui()[output_edit].set_text(out_dir.to_string_lossy().as_ref());
    h.send(Msg::Work(WorkMsg::ExportOutput(
        out_dir.to_string_lossy().into_owned(),
    )));
    h.paint();
    h.click_widget(ok);
    h.paint();
    // If validation asks to build anyway, accept and cancel the running client export.
    if let Some(yes) = dialog_button(&mut h, "Build Anyway") {
        h.click_widget(yes);
        h.paint();
    }
    let cancel = h
        .app()
        .export_dialog
        .as_ref()
        .expect("export dialog still open while running")
        .cancel;
    assert!(
        h.ui()[cancel].is_enabled(),
        "Cancel is enabled while running"
    );
    h.click_widget(cancel);
    h.paint();
    wait_until(&mut h, "canceled export to stop", |app| {
        app.build_state.active_token.is_none() && app.export_dialog.is_none()
    });
    h.paint();
    assert!(
        h.app()
            .output_lines
            .iter()
            .any(|line| line.contains("Export canceled")),
        "cancel is logged as canceled, not complete"
    );
    let leftover: Vec<String> = if out_dir.exists() {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for entry in fs::read_dir(dir).expect("read output") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.push(
                        path.strip_prefix(root)
                            .unwrap_or(&path)
                            .to_string_lossy()
                            .into_owned(),
                    );
                }
            }
        }
        let mut files = Vec::new();
        walk(&out_dir, &out_dir, &mut files);
        files
    } else {
        Vec::new()
    };
    assert!(
        leftover.is_empty(),
        "canceled export leaves no partial files: {leftover:?}"
    );
}

#[test]
fn r2_find_build_validation_dialog_uses_display_helpers_and_show_problems() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-build-dialog") else {
        eprintln!("skipping r2_find_build_validation_dialog: test data is missing");
        return;
    };
    h.send(Msg::Menu(MenuMsg::BuildProject));
    h.paint();
    h.paint();
    assert!(h.app().build_dialog.is_some(), "Build dialog opens");
    let deep_row = h
        .app()
        .build_dialog
        .as_ref()
        .and_then(|dialog| dialog.names.iter().position(|name| name == "deep"))
        .expect("deep target");
    h.send(Msg::Work(WorkMsg::BuildSelect(deep_row)));
    h.paint();
    let ok = h.app().build_dialog.as_ref().expect("build dialog").ok;
    h.click_widget(ok);
    let _ = wait_for_visible_button(&mut h, "Build Anyway");
    h.paint();
    let visible: Vec<_> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: Vec<String> = visible
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    let text = labels.join("\n");
    assert!(
        !text.contains("Location::") && !text.contains("items/") && !text.contains("maps/"),
        "Validation Errors dialog shows plain locations, not internal paths: {text:?}"
    );
    let show = dialog_button(&mut h, "Show Problems").expect("Show Problems button");
    h.click_widget(show);
    h.paint();
    assert!(
        h.app().build_blocked_form.is_none(),
        "Show Problems closes the Validation Errors dialog"
    );
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].is_panel_active(crate::shell::dock::PROBLEMS_ID),
        Some(true),
        "Show Problems brings the Problems panel to the front"
    );
}

#[test]
fn r6_build_result_status_links_and_summary_both_sizes() {
    for (width, height, label) in [(1024u32, 768u32, "1024x768"), (1920, 1080, "1920x1080")] {
        let temp = TempDir::new(&format!("r6-build-result-{label}"));
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("create config dir");
        let project_dir = new_empty_project(&temp, "empty");
        let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        wait_for_open(&mut h);
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui()
                .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
        };
        maximize_main_form(&mut h);
        h.paint();

        h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
        wait_until(&mut h, "clean vanilla build", |app| {
            app.build_state.active_token.is_none()
                && app
                    .output_lines
                    .iter()
                    .any(|line| line.contains("Built Vanilla Server:"))
        });
        h.paint();
        let status = h.app().status;
        let message = h.ui()[status]
            .text(crate::shell::status::MESSAGE)
            .unwrap_or("")
            .to_owned();
        assert!(
            message.starts_with("Built Vanilla Server: ")
                && message.contains(" files, ")
                && message.ends_with(" changed"),
            "{label}: status bar result: {message}"
        );
        assert!(
            !message.contains("0 changed"),
            "{label}: first build changed files: {message}"
        );
        assert!(
            !h.app()
                .documents
                .iter()
                .any(|document| document.key == DocKey::LossReport),
            "{label}: report tab stays closed for a clean build"
        );
        assert!(h.ui()[status].panel_visible(crate::shell::status::REPORT_LINK));
        assert!(h.ui()[status].panel_visible(crate::shell::status::FOLDER_LINK));
        assert!(
            h.app()
                .output_lines
                .iter()
                .any(|line| line.starts_with("Built Vanilla Server: ")),
            "{label}: Output has the result summary"
        );

        let output_panel = h.app().output_panel;
        h.ui().activate_panel(output_panel);
        h.paint();
        h.paint();
        save_app_screenshot(&mut h, &format!("r6-build-result-{label}.png"));

        // The folder link points at the target's output folder.
        h.send(Msg::Status(crate::msg::StatusMsg::PanelClick(
            crate::shell::status::FOLDER_LINK,
        )));
        h.paint();
        let opened = h
            .app()
            .build_state
            .last_opened_folder
            .clone()
            .expect("folder link opens the output folder");
        assert!(
            opened.ends_with("build/vanilla") || opened.ends_with("build\\vanilla"),
            "{label}: folder link path: {opened}"
        );

        // The report link opens the same report on demand and lists the result.
        h.send(Msg::Status(crate::msg::StatusMsg::PanelClick(
            crate::shell::status::REPORT_LINK,
        )));
        h.paint();
        let loss = open_loss_doc(&h);
        assert!(
            loss.content.heading.contains("Build Vanilla Server"),
            "{label}: report heading: {}",
            loss.content.heading
        );
        assert!(
            loss.content.report.is_empty(),
            "{label}: clean build report has nothing to lose"
        );

        // A second identical build reports no changed files.
        h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
        wait_until(&mut h, "second vanilla build", |app| {
            let lines: Vec<&String> = app
                .output_lines
                .iter()
                .filter(|line| line.starts_with("Built Vanilla Server:"))
                .collect();
            app.build_state.active_token.is_none()
                && lines.len() >= 2
                && lines.last().is_some_and(|line| line.ends_with("0 changed"))
        });
        h.paint();
        let message = h.ui()[status]
            .text(crate::shell::status::MESSAGE)
            .unwrap_or("")
            .to_owned();
        assert!(
            message.starts_with("Built Vanilla Server: ") && message.ends_with("0 changed"),
            "{label}: second build reports no changed files: {message}"
        );

        // Closing the project clears the build links from the status bar.
        h.send(Msg::Menu(MenuMsg::CloseProject));
        h.paint();
        assert!(!h.ui()[status].panel_visible(crate::shell::status::REPORT_LINK));
        assert!(!h.ui()[status].panel_visible(crate::shell::status::FOLDER_LINK));
    }
}

#[test]
fn r5_import_rechecks_edits_made_while_saving() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r5_import_rechecks_edits_made_while_saving: server data missing");
        return;
    };
    let temp = TempDir::new("r5-import-during-save");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    real_import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    wait_for_open(&mut h);
    h.paint();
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
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    h.paint();
    open_import_dialog(&mut h);
    add_import_paths(&mut h, &[server.join("pub/dat001.eif")]);
    let row_index = import_row_index(&h, "Items");
    select_import_row(&mut h, row_index);
    h.send(Msg::Work(WorkMsg::ImportExisting(true)));
    h.paint();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    h.paint();
    let ok = h.app().import_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    h.paint();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: "Edited During Import Save".to_owned(),
        coalesce: false,
    }));
    h.paint();
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let dont = wait_for_visible_button(&mut h, "Don't Save");
    h.click_widget(dont);
    wait_for_import(&mut h, Some(&project_dir));
    assert!(
        h.app().import_dialog.is_none(),
        "the import continues after Don't Save without asking again"
    );
}

fn private_test_items_pub_bytes() -> Vec<u8> {
    use eostudio_core::record::{Value, default_record, refs_to_ids};
    use eostudio_formats::codec::{Header, encode};
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("items").expect("items schema");
    let blank = default_record(schema);
    let lookup = |_: &str, _: &Key| None;
    let mut record = refs_to_ids(&blank, schema, &lookup).expect("blank record");
    record.insert("name".into(), Value::Str("Private Test Item".into()));
    let header = Header {
        magic: Some("EIF".into()),
        checksums: vec![1, 2],
        record_count: None,
        version: Some(0),
    };
    encode(schema, "vanilla", &header, &[record]).expect("encode items")
}

fn private_test_deep_shop_bytes() -> Vec<u8> {
    use eostudio_core::record::Value;
    use eostudio_formats::codec::{Header, encode};
    use eostudio_formats::deep;
    let project = Project::from_preset("0.3.x", "Fixture").expect("project");
    let schema = project.schema("shops").expect("shops schema").clone();
    let mut record = deep::blank_record(&schema);
    record.insert("behavior_id".into(), Value::Int(3));
    record.insert("name".into(), Value::Str("Shop".into()));
    record.insert("max_level".into(), Value::Int(252));
    let header = Header {
        magic: Some("ESF".into()),
        checksums: vec![1234, 5678],
        record_count: None,
        version: Some(2),
    };
    encode(&schema, "deep", &header, &[record]).expect("encode deep shop")
}

#[test]
fn import_dialog_leaves_out_unknown_files_for_all_formats() {
    let temp = TempDir::new("import-dialog-unknown");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    let arenas = b"( arenas: [] )\n".to_vec();
    let formats: [(&str, &str, Vec<u8>); 5] = [
        ("vanilla", "pub/dat001.eif", private_test_items_pub_bytes()),
        ("client", "pub/dat001.eif", private_test_items_pub_bytes()),
        (
            "eoserv",
            "shops.ini",
            b"Version = 2\n3.name = Shop\n3.trade = 2,100,50\n".to_vec(),
        ),
        ("deep", "pub/serv_shops.epf", private_test_deep_shop_bytes()),
        ("reoserv", "config/Arenas.ron", arenas),
    ];
    for (format, valid_path, valid_bytes) in formats {
        let source = temp.path.join(format!("source-{format}"));
        let valid = source.join(valid_path);
        fs::create_dir_all(valid.parent().expect("parent")).expect("source dirs");
        fs::write(&valid, valid_bytes).expect("valid file");
        if format == "reoserv" {
            let pub_file = source.join("data/pub/dat001.eif");
            fs::create_dir_all(pub_file.parent().expect("pub dir")).expect("data pub");
            fs::write(&pub_file, private_test_items_pub_bytes()).expect("pub");
        }
        for (name, bytes) in [
            ("accounts.db", b"SQLite format 3\0account".as_slice()),
            ("config.ini", b"password = x".as_slice()),
            (".env", b"TOKEN=x".as_slice()),
            ("sound.wav", b"RIFF-wave".as_slice()),
            (".git/HEAD", b"ref: refs/heads/main\n".as_slice()),
        ] {
            let path = source.join(name);
            fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
            fs::write(&path, bytes).expect("unknown file");
        }
        open_import_dialog(&mut h);
        set_import_target(
            &mut h,
            &temp.path.join(format!("target-{format}")),
            Some("Unknown Import"),
        );
        add_import_paths(&mut h, std::slice::from_ref(&source));
        let row_index = {
            let dialog = h.app().import_dialog.as_ref().expect("dialog open");
            let row = dialog
                .rows
                .iter()
                .position(|row| row.info.label.starts_with("4 files were not imported"))
                .unwrap_or_else(|| {
                    panic!(
                        "{format}: missing not-imported row: {:?}",
                        dialog
                            .rows
                            .iter()
                            .map(|row| row.info.label.clone())
                            .collect::<Vec<_>>()
                    )
                });
            assert!(!dialog.rows[row].info.selectable(), "{format}");
            assert!(
                dialog.rows[row].info.tooltip(0).contains("accounts.db"),
                "{format}: {}",
                dialog.rows[row].info.tooltip(0)
            );
            assert!(
                !dialog.rows.iter().any(|row| row.info.label == "accounts.db"
                    || row.info.label == "config.ini"
                    || row.info.label == ".env"),
                "{format}: no row per unknown file"
            );
            row
        };
        select_import_row(&mut h, row_index);
        {
            let detail_handle = h.app().import_dialog.as_ref().expect("dialog open").detail;
            let detail = h.ui()[detail_handle].caption().to_owned();
            for name in ["accounts.db", "config.ini", ".env", "sound.wav"] {
                assert!(
                    detail.contains(name),
                    "{format}: detail names {name}: {detail}"
                );
            }
        }
        h.press_key(InputKey::Escape, Modifiers::NONE);
        h.paint();
        assert!(h.app().import_dialog.is_none(), "{format}: dialog closed");
    }
}

#[test]
fn import_dialog_unknown_files_are_not_stored_in_the_project() {
    let temp = TempDir::new("import-dialog-does-not-store");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    let source = temp.path.join("source");
    let valid = source.join("pub/dat001.eif");
    fs::create_dir_all(valid.parent().expect("pub")).expect("pub dir");
    fs::write(&valid, private_test_items_pub_bytes()).expect("valid pub");
    for (name, bytes) in [
        ("accounts.db", b"SQLite format 3\0account".as_slice()),
        ("config.ini", b"password = x".as_slice()),
        (".env", b"TOKEN=x".as_slice()),
        ("sound.wav", b"RIFF-wave".as_slice()),
        (".git/HEAD", b"ref: refs/heads/main\n".as_slice()),
    ] {
        let path = source.join(name);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, bytes).expect("unknown file");
    }
    open_import_dialog(&mut h);
    let target = temp.path.join("new_project");
    set_import_target(&mut h, &target, Some("Unknown Import"));
    add_import_paths(&mut h, std::slice::from_ref(&source));
    let ok = h.app().import_dialog.as_ref().expect("dialog").ok;
    assert!(h.ui()[ok].is_enabled());
    h.click_widget(ok);
    wait_for_import(&mut h, Some(&target));
    let open = h.app().open.as_ref().expect("project open");
    assert!(
        !target.join("passthrough").exists(),
        "nothing is stored under passthrough"
    );
    for path in open.project.legacy_passthrough.iter() {
        for forbidden in ["accounts.db", "config.ini", ".env", "sound.wav", "HEAD"] {
            assert!(!path.contains(forbidden), "unexpected file {path}");
        }
    }
    let loss = open_loss_doc(&h);
    assert_eq!(
        loss.content
            .notes
            .iter()
            .filter(|note| note
                .contains("4 files were not imported because EO Studio doesn't edit them."))
            .count(),
        1,
        "the Import Report shows the number once: {:?}",
        loss.content.notes
    );
}

#[test]
fn old_project_passthrough_files_warn_once_and_stay_untouched() {
    let temp = TempDir::new("old-project-passthrough");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let root = new_empty_project(&temp, "old_project");
    for (relative, bytes) in [
        ("passthrough/server/accounts.db", b"SQLite".as_slice()),
        ("passthrough/server/config.ini", b"password = x".as_slice()),
        (
            "passthrough/server/.git/HEAD",
            b"ref: refs/heads/main\n".as_slice(),
        ),
        (
            "passthrough/eoserv/shops.ini",
            b"# old template\n".as_slice(),
        ),
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, bytes).expect("leftover");
    }
    let _hooks = TestHooks::set(Some(config), Some(root.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    wait_for_open(&mut h);
    assert!(
        wait_for_problems(&mut h, Duration::from_secs(30), |h| {
            h.app()
                .problem_state
                .all()
                .iter()
                .any(|problem| problem.code == "unused-passthrough")
        }),
        "the old files warning appears"
    );
    let warnings: Vec<_> = h
        .app()
        .problem_state
        .all()
        .iter()
        .filter(|problem| problem.code == "unused-passthrough")
        .collect();
    assert_eq!(warnings.len(), 1, "one warning for the whole project");
    let message = &warnings[0].message;
    assert!(
        message.contains("This project holds 4 files that EO Studio no longer uses."),
        "{message}"
    );
    for name in ["accounts.db", "config.ini", ".git/HEAD", "eoserv/shops.ini"] {
        assert!(message.contains(name), "warning names {name}: {message}");
    }
    assert!(
        message.contains("Delete them from the passthrough folder")
            && message.contains("account databases and settings first")
            && message.contains("Git history"),
        "{message}"
    );
    let open = h.app().open.as_ref().expect("project open");
    assert_eq!(open.project.legacy_passthrough.len(), 4);
    assert_eq!(
        fs::read(root.join("passthrough/server/accounts.db")).expect("leftover"),
        b"SQLite"
    );
}

struct ImportScanGate {
    released: std::sync::Mutex<bool>,
    wake: std::sync::Condvar,
}

impl ImportScanGate {
    fn new() -> Self {
        Self {
            released: std::sync::Mutex::new(false),
            wake: std::sync::Condvar::new(),
        }
    }

    fn wait(&self) {
        let mut released = self
            .released
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while !*released {
            released = self
                .wake
                .wait(released)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn release(&self) {
        let mut released = self
            .released
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *released = true;
        self.wake.notify_all();
    }
}

struct ImportScanTestFs {
    inner: eostudio_core::project::MemoryFs,
    blocked_path: Option<(String, std::sync::Arc<ImportScanGate>)>,
}

impl eostudio_core::project::Fs for ImportScanTestFs {
    fn read(&self, path: &str) -> Result<Vec<u8>, eostudio_core::project::FsError> {
        self.inner.read(path)
    }

    fn write(&self, path: &str, bytes: &[u8]) -> Result<(), eostudio_core::project::FsError> {
        self.inner.write(path, bytes)
    }

    fn create_dir_all(&self, path: &str) -> Result<(), eostudio_core::project::FsError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(
        &self,
        path: &str,
    ) -> Result<Vec<eostudio_core::project::DirEntry>, eostudio_core::project::FsError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &str) -> Result<bool, eostudio_core::project::FsError> {
        self.inner.exists(path)
    }

    fn remove_file(&self, path: &str) -> Result<(), eostudio_core::project::FsError> {
        self.inner.remove_file(path)
    }

    fn file_metadata(
        &self,
        path: &str,
    ) -> Result<eostudio_core::project::FileMetadata, eostudio_core::project::FsError> {
        if let Some((blocked, gate)) = &self.blocked_path
            && blocked == path
        {
            gate.wait();
        }
        self.inner.file_metadata(path)
    }
}

fn wait_for_import_status(h: &mut Harness<App>, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        h.paint();
        let caption = h
            .app()
            .import_dialog
            .as_ref()
            .map(|dialog| dialog.status_label)
            .map(|label| h.ui()[label].caption().to_owned())
            .unwrap_or_default();
        if caption.contains(needle) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for import status {needle:?}; last: {caption:?}"
        );
        let _ = h.wait_for_message(Duration::from_millis(20));
    }
}

#[test]
fn import_scan_progress_text_formats_thousands() {
    assert_eq!(
        crate::dialogs::import::import_scan_status_text("SomeFolder", 12_300),
        "Looking through SomeFolder\u{2026} 12,300 files"
    );
    assert_eq!(
        crate::dialogs::import::import_scan_status_text("SomeFolder", 1),
        "Looking through SomeFolder\u{2026} 1 file"
    );
}

#[test]
fn import_scan_runs_in_background_and_cancel_discards_it() {
    let temp = TempDir::new("import-scan-cancel");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let gate = std::sync::Arc::new(ImportScanGate::new());
    let fake = std::sync::Arc::new(ImportScanTestFs {
        inner: eostudio_core::project::MemoryFs::new(),
        blocked_path: Some(("FakeFolder".to_owned(), gate.clone())),
    });
    <eostudio_core::project::MemoryFs as eostudio_core::project::Fs>::create_dir_all(
        &fake.inner,
        "FakeFolder",
    )
    .expect("root dir");
    <eostudio_core::project::MemoryFs as eostudio_core::project::Fs>::write(
        &fake.inner,
        "FakeFolder/notes.txt",
        b"private",
    )
    .expect("file");
    let _scan = crate::dialogs::import::set_import_scan_test(Some(fake), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![PathBuf::from(
        "FakeFolder",
    )])));
    h.paint();
    wait_for_import_status(&mut h, "Looking through FakeFolder");
    {
        let dialog = h.app().import_dialog.as_ref().expect("dialog open");
        let (scanning, ok, cancel, rows_empty) = (
            dialog.scanning(),
            dialog.ok,
            dialog.cancel,
            dialog.rows.is_empty(),
        );
        assert!(scanning, "scan is still running in the background");
        assert!(!h.ui()[ok].is_enabled(), "Import waits for the scan");
        assert!(h.ui()[cancel].is_enabled(), "Cancel stays usable");
        assert!(rows_empty, "nothing half-scanned is listed");
    }
    let cancel = h.app().import_dialog.as_ref().expect("dialog open").cancel;
    h.click_widget(cancel);
    h.paint();
    assert!(
        h.app().import_dialog.is_none(),
        "Cancel closes the dialog and stops the scan"
    );
    gate.release();
}

#[test]
fn import_scan_adding_another_folder_stops_and_discards_the_first() {
    let temp = TempDir::new("import-scan-replace");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let gate = std::sync::Arc::new(ImportScanGate::new());
    let fake = std::sync::Arc::new(ImportScanTestFs {
        inner: eostudio_core::project::MemoryFs::new(),
        blocked_path: Some(("FolderA".to_owned(), gate.clone())),
    });
    {
        use eostudio_core::project::{Fs as _, MemoryFs};
        MemoryFs::create_dir_all(&fake.inner, "FolderA").expect("A");
        MemoryFs::write(&fake.inner, "FolderA/secretA.txt", b"secret").expect("A file");
        MemoryFs::create_dir_all(&fake.inner, "FolderB").expect("B");
        MemoryFs::write(&fake.inner, "FolderB/notes.txt", b"notes").expect("B file");
    }
    let _scan = crate::dialogs::import::set_import_scan_test(Some(fake), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    let first = PathBuf::from("FolderA");
    h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![first])));
    h.paint();
    wait_for_import_status(&mut h, "Looking through FolderA");
    let second = PathBuf::from("FolderB");
    h.send(Msg::Work(WorkMsg::ImportAddPaths(vec![second])));
    h.paint();
    wait_for_import_scan(&mut h);
    gate.release();
    let dialog = h.app().import_dialog.as_ref().expect("dialog open");
    assert!(
        dialog
            .not_imported
            .iter()
            .any(|name| name == "FolderB/notes.txt"),
        "the new folder finished: {:?}",
        dialog.not_imported
    );
    assert!(
        !dialog
            .not_imported
            .iter()
            .any(|name| name.contains("secretA")),
        "the stopped scan left nothing behind: {:?}",
        dialog.not_imported
    );
    assert!(dialog.added_paths.contains("FolderB"));
    assert!(!dialog.added_paths.contains("FolderA"));
}

#[test]
fn import_scan_entry_limit_shows_the_plain_message() {
    let temp = TempDir::new("import-scan-limit");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let source = temp.path.join("source");
    fs::create_dir_all(&source).expect("source dir");
    for index in 0..4 {
        fs::write(source.join(format!("file{index}.txt")), b"x").expect("file");
    }
    let _hooks = TestHooks::set(Some(config), None);
    let _scan = crate::dialogs::import::set_import_scan_test(None, Some(3));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();
    open_import_dialog(&mut h);
    add_import_paths(&mut h, std::slice::from_ref(&source));
    let dialog = h.app().import_dialog.as_ref().expect("dialog open");
    let ok = dialog.ok;
    assert_eq!(
        dialog.add_error.as_deref(),
        Some("This folder holds too many files. Choose the server or client folder itself.")
    );
    assert!(dialog.rows.is_empty(), "nothing partial is listed");
    assert!(dialog.added_paths.is_empty());
    assert!(!h.ui()[ok].is_enabled());
}

#[test]
fn new_project_defaults_to_documents_or_home_without_a_configured_folder() {
    let temp = TempDir::new("new-project-default-folder");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let home = temp.path.join("home");
    fs::create_dir_all(&home).expect("create injected home");
    let hooks = TestHooks::set(Some(config), None);
    hooks.home_folder(home.clone());
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    h.paint();

    // No Documents folder: the home folder is the parent.
    h.send(Msg::Menu(MenuMsg::NewProject));
    h.paint();
    let dialog = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project opens");
    let folder_edit = dialog.folder_edit;
    assert_eq!(
        h.ui()[folder_edit].text(),
        home.join("New Project").to_string_lossy(),
        "without Documents, New Project starts in the home folder"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
    assert!(h.app().new_project_dialog.is_none());

    // A Documents folder wins over the home folder.
    let documents = home.join("Documents");
    fs::create_dir_all(&documents).expect("create Documents");
    h.send(Msg::Menu(MenuMsg::NewProject));
    h.paint();
    let dialog = h
        .app()
        .new_project_dialog
        .as_ref()
        .expect("New Project opens");
    let folder_edit = dialog.folder_edit;
    assert_eq!(
        h.ui()[folder_edit].text(),
        documents.join("New Project").to_string_lossy(),
        "with Documents present, New Project uses it"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    h.paint();
}
