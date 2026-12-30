use super::harness::*;

use std::collections::BTreeSet;
use std::sync::Arc;

use bevel::Edit;
use eostudio_core::edit::Command;
use eostudio_formats::client::{self, edf_project_from_toml, edf_project_to_toml};
use eostudio_formats::edf::EdfEncoding;

use crate::msg::{HelpDocMsg, MenuMsg, StringsMsg};

fn load_project(h: &mut Harness<App>, _project_dir: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let _ = h.render();
}

fn button_with_caption(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    let widgets = h.widgets::<Button<Msg>>();
    widgets.into_iter().find(|button| {
        h.ui()[*button].caption().replace('&', "") == caption && h.widget_rect(*button).is_some()
    })
}

fn type_into(h: &mut Harness<App>, edit: Handle<Edit<Msg>>, text: &str) {
    h.focus_widget(edit);
    h.ui()[edit].select_all();
    if text.is_empty() {
        h.press_key(InputKey::Backspace, Modifiers::NONE);
    } else {
        h.type_text(text);
    }
    let _ = h.render();
}

fn load_fixture(label: &str) -> Option<(Harness<App>, TempDir, TestHooks, Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    super::fixture::materialize_client_named(
        &server,
        &client_dir,
        &project_dir,
        "M6 A Test Project",
    );
    Some(open_fixture(temp, config, project_dir, 1100, 720))
}

fn load_fixture_with(
    label: &str,
    modify: impl FnOnce(&mut Project),
) -> Option<(Harness<App>, TempDir, TestHooks, Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    super::fixture::prepare_client_project(
        &server,
        &client_dir,
        &project_dir,
        "M6 A Test Project",
        modify,
    );
    Some(open_fixture(temp, config, project_dir, 1100, 720))
}

/// Real server+client import for client-data tests whose subject is the import itself.
fn load_real_import_fixture(
    label: &str,
) -> Option<(Harness<App>, TempDir, TestHooks, Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    real_import_test_project_with_client(&server, &client_dir, &project_dir);
    Some(open_fixture(temp, config, project_dir, 1100, 720))
}

fn load_fixture_at(
    label: &str,
    width: u32,
    height: u32,
) -> Option<(Harness<App>, TempDir, TestHooks, Arc<Project>)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    super::fixture::materialize_client_named(
        &server,
        &client_dir,
        &project_dir,
        "M6 A Test Project",
    );
    Some(open_fixture(temp, config, project_dir, width, height))
}

fn open_fixture(
    temp: TempDir,
    config: PathBuf,
    project_dir: PathBuf,
    width: u32,
    height: u32,
) -> (Harness<App>, TempDir, TestHooks, Arc<Project>) {
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    load_project(&mut h, &project_dir);
    let project = h.app().open.as_ref().expect("open").project.clone();
    (h, temp, hooks, project)
}

fn project_edf(project: &Project, file: &str) -> eostudio_formats::edf::EdfFile {
    let bytes = project
        .client_files
        .get(file)
        .unwrap_or_else(|| panic!("missing project client file {file}"));
    edf_project_from_toml(file, bytes).unwrap_or_else(|error| panic!("parse {file}: {error}"))
}

fn client_source(name: &str) -> Vec<u8> {
    let dir = eostudio_testdata::client()
        .expect("client test data")
        .join("data");
    fs::read(dir.join(name)).unwrap_or_else(|error| panic!("read {name}: {error}"))
}

fn document_panel_title(h: &mut Harness<App>, doc: &DocKey) -> String {
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .unwrap_or_else(|| panic!("document {doc:?} open"))
        .panel;
    h.ui()[panel].title().to_owned()
}

fn expand_tree_section(h: &mut Harness<App>, section: &str) {
    let tree = h.app().project_tree;
    let node = h.ui()[tree]
        .find(section)
        .unwrap_or_else(|| panic!("tree section {section}"));
    h.send(Msg::Tree(TreeMsg::Expand(node)));
    let _ = h.render();
}

fn export_client_map(temp: &TempDir) -> BTreeMap<String, Vec<u8>> {
    let root = temp.path.join("project");
    let root_text = root.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root_text).expect("load saved project");
    client::export(&mut project, &NativeFs, &root_text)
        .expect("export client project")
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect()
}

fn current_project(h: &Harness<App>) -> Arc<Project> {
    h.app().open.as_ref().unwrap().project.clone()
}

fn help_source(project: &Project, file: &str) -> String {
    String::from_utf8(project.client_files.get(file).cloned().unwrap_or_default())
        .expect("help source UTF-8")
}

fn append_help_line(source: &str, line: &str) -> String {
    let mut out = source.to_owned();
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(line);
    out.push('\n');
    out
}

#[test]
fn m6_a_edf_grid_edits_filter_moves_and_undoes() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("m6-a-edf") else {
        eprintln!("skipping m6_a_edf_grid_edits_filter_moves_and_undoes: test data is missing");
        return;
    };
    let doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let (grid, search) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("EDF document");
        let strings = document.strings.as_ref().expect("strings state");
        (strings.grid, strings.search)
    };
    let total_lines = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.edf.lines.len())
        .unwrap_or(0);
    assert!(total_lines > 5, "dat001 has credit lines");

    // Filter box narrows the grid; every visible row matches.
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: "a".to_owned(),
    }));
    let _ = h.render();
    let filtered = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.visible.clone())
        .unwrap_or_default();
    assert!(!filtered.is_empty());
    assert!(filtered.len() < total_lines);
    assert_eq!(h.ui()[search].text(), "a");
    for index in &filtered {
        let line = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .map(|strings| strings.edf.lines[*index].to_lowercase())
            .unwrap_or_default();
        assert!(line.contains('a') || (index + 1).to_string().contains('a'));
    }
    assert!(h.ui()[grid].rows() == filtered.len());
    // The Text column fills the remaining grid width, leaving only the row
    // border/scrollbar, and follows a document resize.
    let grid_width = |h: &Harness<App>| h.widget_rect(grid).expect("grid visible").width;
    let text_column = |h: &mut Harness<App>| h.ui()[grid].columns()[1].get_width();
    assert_eq!(h.ui()[grid].columns()[0].get_width(), 58);
    let initial_text = text_column(&mut h);
    let initial_grid = grid_width(&h);
    assert!(
        initial_text >= initial_grid - 58 - 24,
        "Text column ({initial_text}) fills grid ({initial_grid})"
    );
    assert!(
        initial_text <= initial_grid - 58,
        "Text column ({initial_text}) leaves room for the grid frame ({initial_grid})"
    );
    save_app_screenshot(&mut h, "m6-a2-edf-grid.png");

    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1500, 720);
    let _ = h.render();
    let _ = h.render();
    let wide_text = text_column(&mut h);
    let wide_grid = grid_width(&h);
    assert!(
        wide_grid > initial_grid + 300,
        "document widens with the window: {initial_grid} -> {wide_grid}"
    );
    assert!(
        wide_text > initial_text + 300,
        "Text column widens with the document: {initial_text} -> {wide_text}"
    );
    assert!(
        wide_text >= wide_grid - 58 - 24,
        "Text column ({wide_text}) fills the wider grid ({wide_grid})"
    );
    h.ui().set_form_size(main_form, 1100, 720);
    let _ = h.render();
    let _ = h.render();

    let baseline_lines = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.edf.lines.clone())
        .unwrap_or_default();

    // Edit a cell in place, then undo/redo on the document stack.
    let first_visible = filtered[0];
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: doc.clone(),
        row: 0,
        col: 1,
        text: "Edited credit line".to_owned(),
    }));
    let _ = h.render();
    let edited_line = |h: &Harness<App>| -> String {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("doc");
        let strings = document.strings.as_ref().expect("strings");
        let bytes = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get("strings/dat001.toml")
            .expect("project file");
        edf_project_from_toml("strings/dat001.toml", bytes)
            .expect("parse")
            .lines
            .get(strings.selected.unwrap_or(first_visible))
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(edited_line(&h), "Edited credit line");
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.undo.len()),
        Some(1)
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(edited_line(&h), baseline_lines[first_visible]);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(edited_line(&h), "Edited credit line");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Add, insert, move and remove lines, each undoable and redoable.
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: String::new(),
    }));
    let _ = h.render();
    let cleared_text = text_column(&mut h);
    assert!(
        cleared_text <= initial_text && cleared_text >= initial_text - 16,
        "clearing the filter keeps the fill column within the scrollbar allowance: {cleared_text} vs {initial_text}"
    );
    let lines_of = |h: &Harness<App>| -> Vec<String> {
        let bytes = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get("strings/dat001.toml")
            .expect("file");
        edf_project_from_toml("strings/dat001.toml", bytes)
            .expect("parse")
            .lines
    };
    let baseline = lines_of(&h);
    h.send(Msg::Strings(StringsMsg::AddLine { doc: doc.clone() }));
    let _ = h.render();
    let added = lines_of(&h);
    assert_eq!(added.len(), baseline.len() + 1);
    assert_eq!(added.last().map(String::as_str), Some(""));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(lines_of(&h), baseline);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(lines_of(&h).len(), baseline.len() + 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 1,
    }));
    h.send(Msg::Strings(StringsMsg::InsertLine { doc: doc.clone() }));
    let _ = h.render();
    let inserted = lines_of(&h);
    assert_eq!(inserted.len(), baseline.len() + 1);
    assert_eq!(inserted[1], "");
    assert_eq!(inserted[2], baseline[1]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(lines_of(&h), baseline);

    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    h.send(Msg::Strings(StringsMsg::MoveLine {
        doc: doc.clone(),
        delta: 1,
    }));
    let _ = h.render();
    let moved = lines_of(&h);
    assert_eq!(moved[0], baseline[1]);
    assert_eq!(moved[1], baseline[0]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(lines_of(&h), baseline);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(lines_of(&h)[0], baseline[1]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    h.send(Msg::Strings(StringsMsg::RemoveLine { doc: doc.clone() }));
    let _ = h.render();
    let removed = lines_of(&h);
    assert_eq!(removed, baseline[1..]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(lines_of(&h), baseline);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(lines_of(&h), baseline[1..]);
}

#[test]
fn m6_a_edf_preserves_encoding_and_trailing_newline_through_save_load_export_import() {
    let Some((mut h, temp, _hooks, _project)) = load_real_import_fixture("m6-a-edf-export") else {
        eprintln!("skipping m6_a_edf_preserves_encoding: test data is missing");
        return;
    };
    let stem = "dat005";
    let file = format!("strings/{stem}.toml");
    let doc = DocKey::Text(file.clone());
    let original = edf_project_from_toml(
        &file,
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get(&file)
            .expect("dat005"),
    )
    .expect("parse dat005");
    assert_eq!(original.encoding, EdfEncoding::LineScramble(7));
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: doc.clone(),
        row: 0,
        col: 1,
        text: "Edited English dialog line".to_owned(),
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();

    let project_dir = temp.path.join("project");
    let saved_toml =
        fs::read(project_dir.join(format!("client/strings/{stem}.toml"))).expect("saved EDF TOML");
    let saved = edf_project_from_toml(&file, &saved_toml).expect("parse saved");
    assert_eq!(saved.encoding, original.encoding);
    assert_eq!(saved.trailing_newline, original.trailing_newline);
    assert_eq!(
        saved.lines.first().map(String::as_str),
        Some("Edited English dialog line")
    );

    let root = project_dir.to_string_lossy().into_owned();
    let mut loaded = Project::load(&NativeFs, &root).expect("load saved project");
    let exported = client::export(&mut loaded, &NativeFs, &root).expect("export client");
    let edf_file = exported
        .iter()
        .find(|file| file.path == format!("data/{stem}.edf"))
        .expect("exported EDF");
    let decoded = eostudio_formats::edf::decode_file(&format!("{stem}.edf"), &edf_file.bytes)
        .expect("decode exported EDF");
    assert_eq!(decoded.encoding, original.encoding);
    assert_eq!(decoded.trailing_newline, original.trailing_newline);
    assert_eq!(
        decoded.lines.first().map(String::as_str),
        Some("Edited English dialog line")
    );

    // Export -> import into a fresh project is stable.
    let mut fresh = Project::from_preset("0.0.28", "M6 A Reimport").expect("preset");
    let report = client::import(std::slice::from_ref(edf_file), &mut fresh).expect("reimport EDF");
    assert_eq!(report.counts.get("edf"), Some(&1));
    let reimported = fresh.client_files.get(&file).expect("reimported EDF");
    let reimported_edf = edf_project_from_toml(&file, reimported).expect("parse reimported");
    assert_eq!(reimported_edf, decoded);
    let rewritten = edf_project_to_toml(&decoded).expect("canonical TOML");
    assert_eq!(rewritten, saved_toml);
}

#[test]
fn m6_a_unchanged_client_files_export_byte_identically() {
    let Some((_h, temp, _hooks, _project)) = load_fixture("m6-a-unchanged") else {
        eprintln!(
            "skipping m6_a_unchanged_client_files_export_byte_identically: test data is missing"
        );
        return;
    };
    let client_dir = eostudio_testdata::client().expect("client data");
    let project_dir = temp.path.join("project");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("load fixture");
    let exported = client::export(&mut project, &NativeFs, &root).expect("export");
    let exported_map: BTreeMap<String, Vec<u8>> = exported
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect();
    let mut checked = 0usize;
    let data_dir = client_dir.join("data");
    for entry in fs::read_dir(&data_dir).expect("read data dir") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".edf") {
            continue;
        }
        let source = fs::read(&path).expect("read edf");
        assert_eq!(
            exported_map.get(&format!("data/{name}")),
            Some(&source),
            "EDF {name} exported byte-identically"
        );
        checked += 1;
    }
    let help_dir = client_dir.join("help");
    for entry in fs::read_dir(&help_dir).expect("read help dir") {
        let path = entry.expect("entry").path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".ehf") {
            continue;
        }
        let source = fs::read(&path).expect("read ehf");
        assert_eq!(
            exported_map.get(&format!("help/{name}")),
            Some(&source),
            "EHF {name} exported byte-identically"
        );
        checked += 1;
    }
    assert!(checked >= 30, "checked EDF and EHF files");
}

#[test]
fn m6_a_help_preview_renders_tags_and_links_open_pages() {
    let source = "<bold>Bold heading\n<newline>\n<normal noicon>No icon line\n<newline>\n<normal>Icon line\n<newline>\n<link index>Back to index\n<newline>\n<title>\n";
    let lines = crate::help_doc::render_help_preview(source, Some("Clicked title"), |text| {
        (text.len() as i32) * 8
    });
    let find = |text: &str| lines.iter().find(|line| line.text == text).cloned();
    let bold = find("Bold heading").expect("bold line");
    assert!(bold.bold && bold.underline && bold.icon);
    let no_icon = find("No icon line").expect("no icon line");
    assert!(!no_icon.icon && !no_icon.underline && !no_icon.bold);
    let icon = find("Icon line").expect("icon line");
    assert!(icon.icon && !icon.underline);
    let link = find("Back to index").expect("link line");
    assert_eq!(link.link.as_deref(), Some("index"));
    assert!(link.underline && !link.icon);
    let title = find("Clicked title").expect("title line");
    assert!(title.bold && title.underline && title.link.is_none());
    assert!(
        lines
            .iter()
            .any(|line| line.text.is_empty() && !line.underline && !line.icon),
        "<newline> adds a blank row"
    );

    let Some((mut h, _temp, _hooks, _project)) = load_fixture("m6-a-help") else {
        eprintln!(
            "skipping m6_a_help_preview_renders_tags_and_links_open_pages: test data is missing"
        );
        return;
    };
    let index_doc = DocKey::Text("help/index.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(index_doc.clone())));
    let _ = h.render();
    let (target, row) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == index_doc)
            .expect("index doc");
        let help = document.help.as_ref().expect("help state");
        help.preview
            .iter()
            .enumerate()
            .find_map(|(row, line)| {
                (line.link.as_deref() == Some("buttons")).then(|| (line.text.clone(), row))
            })
            .expect("index links to buttons")
    };
    h.send(Msg::HelpDoc(HelpDocMsg::PreviewClick {
        doc: index_doc.clone(),
        x: 60,
        y: 4 + row as i32 * 14 + 2,
    }));
    let _ = h.render();
    let buttons_doc = DocKey::Text("help/buttons.txt".to_owned());
    let opened = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == buttons_doc)
        .expect("link opens buttons page");
    let help = opened.help.as_ref().expect("buttons help state");
    assert_eq!(help.title_text.as_deref(), Some(target.as_str()));
    assert!(
        help.preview
            .iter()
            .any(|line| line.text == target && line.bold && line.underline),
        "title line shows the clicked link text"
    );
    save_app_screenshot(&mut h, "m6-a-help-editor.png");
}

#[test]
fn m6_a_help_source_edit_undo_redo_coalesces_and_validates() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("m6-a-help-edit") else {
        eprintln!(
            "skipping m6_a_help_source_edit_undo_redo_coalesces_and_validates: test data is missing"
        );
        return;
    };
    let doc = DocKey::Text("help/buttons.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let original = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .client_files
        .get("help/buttons.txt")
        .cloned()
        .expect("buttons source");
    let text0 = help_source(
        h.app().open.as_ref().unwrap().project.as_ref(),
        "help/buttons.txt",
    );
    let text1 = format!("{text0}a");
    let text2 = format!("{text0}ab");
    let text3 = format!("{text0}abc");
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: text1,
    }));
    let _ = h.render();
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: text2,
    }));
    let _ = h.render();
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: text3.clone(),
    }));
    let _ = h.render();
    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("doc");
        assert_eq!(document.undo.len(), 1, "typing coalesces into one step");
        let help = document.help.as_ref().expect("help");
        assert!(
            help.preview
                .iter()
                .any(|line| line.text == "Back to indexabc"),
            "preview refreshes from the edited source"
        );
        let memo = help.memo;
        assert_eq!(h.ui()[memo].text(), text3);
    }
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get("help/buttons.txt"),
        Some(&text3.clone().into_bytes())
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get("help/buttons.txt"),
        Some(&original)
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get("help/buttons.txt"),
        Some(&text3.clone().into_bytes())
    );

    // Unknown tags and broken links appear as Problems validation findings.
    let bad = append_help_line(&text3, "<bogus>Bad tag\n<link nowhere>Missing page");
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged { doc, text: bad }));
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    let problems = eostudio_core::validate::validate(&open.project, &open.refs);
    assert!(
        problems.iter().any(|problem| {
            problem.code == eostudio_core::validate::HELP_UNKNOWN_TAG
                && problem.message.contains("bogus")
        }),
        "unknown tag is reported"
    );
    assert!(
        problems.iter().any(|problem| {
            problem.code == eostudio_core::validate::HELP_BROKEN_LINK
                && problem.message.contains("nowhere")
        }),
        "broken link is reported"
    );
    assert!(
        problems.iter().any(
            |problem| problem.code == eostudio_core::validate::HELP_BROKEN_LINK
                && problem.message.contains("parties")
        ),
        "real emoticons/index broken link is reported"
    );
}

#[test]
fn m6_a_help_page_new_rename_delete_links_and_dialog() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("m6-a-help-crud") else {
        eprintln!(
            "skipping m6_a_help_page_new_rename_delete_links_and_dialog: test data is missing"
        );
        return;
    };
    let index_has_link = |h: &Harness<App>, target: &str| -> bool {
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .client_files
            .get("help/index.txt")
            .map(|bytes| {
                String::from_utf8_lossy(bytes).contains(&format!("<link {target}>1.1 Buttons"))
            })
            .unwrap_or(false)
    };
    assert!(index_has_link(&h, "buttons"));

    // New help page from the tree section.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:help".to_owned(),
    }));
    let _ = h.render();
    let edit = h
        .app()
        .new_help_dialog
        .as_ref()
        .expect("new help dialog")
        .edit;
    type_into(&mut h, edit, "getting_started");
    let ok = h.app().new_help_dialog.as_ref().unwrap().ok;
    assert!(h.ui()[ok].is_enabled());
    h.click_widget(ok);
    let _ = h.render();
    assert!(h.app().new_help_dialog.is_none());
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/getting_started.txt"),
        "new page created"
    );
    let meta = current_project(&h)
        .client_files
        .get("help/_meta.toml")
        .cloned()
        .expect("meta");
    assert!(String::from_utf8_lossy(&meta).contains("getting_started.ehf"));
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        !current_project(&h)
            .client_files
            .contains_key("help/getting_started.txt")
    );

    // Rename rewrites links and meta as one project command; undo restores all.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: "help:help/buttons.txt".to_owned(),
    }));
    let _ = h.render();
    let edit = h
        .app()
        .rename_key_dialog
        .as_ref()
        .expect("rename dialog")
        .edit;
    type_into(&mut h, edit, "controls");
    let ok = h.app().rename_key_dialog.as_ref().unwrap().ok;
    assert!(h.ui()[ok].is_enabled(), "rename help page valid");
    save_app_screenshot(&mut h, "m6-a-help-rename-dialog.png");
    h.click_widget(ok);
    let _ = h.render();
    assert!(h.app().rename_key_dialog.is_none());
    assert!(
        !current_project(&h)
            .client_files
            .contains_key("help/buttons.txt")
    );
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/controls.txt")
    );
    assert!(index_has_link(&h, "controls"));
    assert!(!index_has_link(&h, "buttons"));
    let meta = current_project(&h)
        .client_files
        .get("help/_meta.toml")
        .cloned()
        .unwrap();
    let meta_text = String::from_utf8_lossy(&meta);
    assert!(meta_text.contains("controls.ehf"));
    assert!(!meta_text.contains("buttons.ehf"));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/buttons.txt")
    );
    assert!(index_has_link(&h, "buttons"));
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/controls.txt")
    );
    assert!(index_has_link(&h, "controls"));
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Delete lists every linking page with links (D17).
    let links = crate::help_doc::help_links_to(current_project(&h).as_ref(), "index");
    assert!(!links.is_empty());
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: "help:help/index.txt".to_owned(),
    }));
    let _ = h.render();
    assert!(h.app().delete_dialog.is_some(), "delete dialog opens");
    let dialog_links: Vec<Handle<bevel::LinkLabel<Msg>>> = h
        .widgets::<bevel::LinkLabel<Msg>>()
        .into_iter()
        .filter(|link| h.widget_rect(*link).is_some() && !is_start_page_link(h.app(), link.id()))
        .collect();
    assert_eq!(dialog_links.len(), links.len());
    let captions: Vec<String> = dialog_links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        captions
            .iter()
            .any(|caption| { caption.contains("Buttons") && caption.contains("Back to index") }),
        "linking page and line are listed: {captions:?}"
    );
    save_app_screenshot(&mut h, "m6-a-help-delete-dialog.png");

    // Clicking a linking page opens it at the linking line.
    let buttons_link = captions
        .iter()
        .position(|caption| caption.starts_with("Buttons"))
        .map(|index| dialog_links[index])
        .expect("buttons linking row");
    h.click_widget(buttons_link);
    let _ = h.render();
    assert!(h.app().delete_dialog.is_none());
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Text("help/buttons.txt".to_owned()))
    );

    // Confirm the delete: page gone, links left dangling in Problems.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: "help:help/index.txt".to_owned(),
    }));
    let _ = h.render();
    let delete_button = button_with_caption(&mut h, "Delete Anyway").expect("Delete Anyway button");
    h.click_widget(delete_button);
    let _ = h.render();
    assert!(h.app().delete_dialog.is_none());
    assert!(
        !current_project(&h)
            .client_files
            .contains_key("help/index.txt")
    );
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/buttons.txt")
    );
    let open = h.app().open.as_ref().unwrap();
    let problems = eostudio_core::validate::validate(&open.project, &open.refs);
    assert!(problems.iter().any(|problem| {
        problem.code == eostudio_core::validate::HELP_BROKEN_LINK
            && problem.message.contains("index")
    }));
    // Project undo restores the deleted page.
    h.focus_widget(h.app().project_tree);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/index.txt")
    );
}

#[test]
fn m6_a_edited_help_survives_save_load_export_import() {
    let Some((mut h, temp, _hooks, _project)) = load_real_import_fixture("m6-a-cycle") else {
        eprintln!(
            "skipping m6_a_edited_help_survives_save_load_export_import: test data is missing"
        );
        return;
    };
    let help_doc = DocKey::Text("help/buttons.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(help_doc.clone())));
    let _ = h.render();
    let source = help_source(
        h.app().open.as_ref().unwrap().project.as_ref(),
        "help/buttons.txt",
    );
    let edited_help = append_help_line(&source, "<normal noicon>Round trip note");
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: help_doc,
        text: edited_help.clone(),
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();

    let project_dir = temp.path.join("project");
    let root = project_dir.to_string_lossy().into_owned();
    let mut loaded = Project::load(&NativeFs, &root).expect("load saved");
    let exported = client::export(&mut loaded, &NativeFs, &root).expect("export");
    let ehf = exported
        .iter()
        .find(|file| file.path == "help/buttons.ehf")
        .expect("exported buttons.ehf");
    let page = eostudio_formats::ehf::decode_file("buttons.ehf", &ehf.bytes).expect("decode ehf");
    assert!(
        page.lines
            .iter()
            .any(|line| line.encode().contains("Round trip note")),
        "edited help line exported"
    );

    // Export -> import into a fresh project keeps the edit.
    let mut fresh = Project::from_preset("0.0.28", "M6 A Reimport").expect("preset");
    client::import(std::slice::from_ref(ehf), &mut fresh).expect("reimport client files");
    let reimported_help = fresh
        .client_files
        .get("help/buttons.txt")
        .expect("reimported help");
    let reimported_help = String::from_utf8(reimported_help.clone()).expect("utf8");
    assert!(reimported_help.contains("Round trip note"));
}

#[test]
fn m6_a_command_labels_for_client_files() {
    let command = Command::SetClientFile {
        path: "client/help/demo.txt".to_owned(),
        before: None,
        after: Some(b"<title>\n".to_vec()),
    };
    assert_eq!(command.label(), "Create client/help/demo.txt");
}

#[test]
fn m6_a2_passthrough_files_are_not_shown_or_openable() {
    let Some((mut h, _temp, _hooks, project)) = load_fixture("m6-a2-passthrough") else {
        eprintln!(
            "skipping m6_a2_passthrough_files_are_not_shown_or_openable: test data is missing"
        );
        return;
    };
    let passthrough_key = project
        .passthrough
        .keys()
        .find(|key| key.starts_with("client/"))
        .cloned()
        .expect("client import keeps unmodeled files under passthrough/client/");
    let tree = h.app().project_tree;
    assert!(
        h.ui()[tree].find("table:clientfiles").is_none(),
        "there is no Client Files tree section"
    );
    let doc = DocKey::Text(format!("passthrough/{passthrough_key}"));
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "passthrough documents do not open"
    );
}

#[test]
fn m11_final_strings_editor_opens_at_first_line() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("m11-final-strings-top") else {
        eprintln!("skipping m11_final_strings_editor_opens_at_first_line: test data is missing");
        return;
    };
    let doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("strings document open");
    assert_eq!(
        h.ui()[grid].top_row(),
        0,
        "the strings grid opens at line 1, not scrolled past the first lines"
    );
    assert_eq!(h.ui()[grid].cell(0, 0), "1");
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .and_then(|strings| strings.selected),
        Some(0),
        "opening selects the first line without scrolling away from it"
    );
}

#[test]
fn fb5_client_credits_check_is_generated_read_only_and_round_trips() {
    let Some((mut h, temp, _hooks, project)) = load_fixture("fb5-client-credits") else {
        eprintln!("skipping fb5_client_credits_check: test data is missing");
        return;
    };
    // The generated check is not stored as an editable string table, and it
    // sits under Credits as a child instead of cluttering the main list.
    assert!(
        !project.client_files.contains_key("strings/dat002.toml"),
        "dat002 is derived and not stored as an editable table"
    );
    expand_tree_section(&mut h, "table:strings");
    let tree = h.app().project_tree;
    let section_node = h.ui()[tree]
        .find("table:strings")
        .expect("Client Strings tree section");
    let main_children = h.ui()[tree]
        .children(section_node)
        .expect("Client Strings children")
        .to_vec();
    assert!(
        main_children
            .iter()
            .all(|node| h.ui()[tree].caption(*node) != Some("Credits Check")),
        "Credits Check is not a top-level row under Client Strings"
    );
    let credits_node = h.ui()[tree]
        .find("string:strings/dat001.toml")
        .expect("Credits tree row");
    let child_nodes = h.ui()[tree]
        .children(credits_node)
        .expect("Credits has a generated child")
        .to_vec();
    let derived_node = child_nodes
        .iter()
        .copied()
        .find(|node| h.ui()[tree].caption(*node) == Some("Credits Check"))
        .expect("Credits Check tree child");
    assert_eq!(
        h.ui()[tree].find("string:strings/dat002.toml"),
        Some(derived_node)
    );

    let doc = DocKey::Text("strings/dat002.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let (
        grid,
        info,
        title_label,
        explanation,
        value,
        link,
        search,
        add_button,
        sort_button,
        undo_len,
    ) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("credits check document");
        let strings = document.strings.as_ref().expect("strings state");
        assert!(strings.read_only, "credits check is read-only");
        (
            strings.grid,
            strings.info,
            strings.title_label,
            strings
                .derived_explanation
                .expect("explanation label on credits check page"),
            strings
                .derived_value
                .expect("current value box on credits check page"),
            strings
                .derived_link
                .expect("link to Credits on credits check page"),
            strings.search,
            strings.add_button,
            strings.sort_button,
            document.undo.len(),
        )
    };
    assert_eq!(document_panel_title(&mut h, &doc), "Credits Check");
    assert_eq!(h.ui()[title_label].caption(), "Credits Check");
    let detail = h.ui()[info].caption().to_owned();
    assert!(
        detail.contains("Generated from Credits") && detail.contains("Read-only"),
        "plain explanation: {detail}"
    );
    assert!(
        !detail.contains("dat0")
            && !detail.to_lowercase().contains("scrambl")
            && !detail.to_lowercase().contains("variant"),
        "header detail stays plain: {detail}"
    );
    let expected_explanation = "Generated automatically from Credits when you export. The game uses it to check the credits haven't been changed.";
    assert_eq!(h.ui()[explanation].caption(), expected_explanation);
    assert!(!h.ui()[grid].is_visible(), "the one-row grid is gone");
    assert_eq!(h.ui()[grid].rows(), 0);
    assert!(!h.ui()[search].is_visible());
    assert!(!h.ui()[add_button].is_visible());
    assert!(!h.ui()[sort_button].is_visible());
    let expected_check = String::from_utf8(client_source("dat002.edf")).expect("UTF-8 check");
    assert!(h.ui()[value].is_read_only(), "value box is read-only");
    assert_eq!(h.ui()[value].text(), expected_check);
    assert_eq!(h.ui()[link].caption(), "Open Credits");
    assert_eq!(
        eostudio_formats::edf::credits_check_text(&client_source("dat001.edf")),
        expected_check,
        "computed checksum of the real credits equals the real check file"
    );

    // Trying to edit the generated document changes nothing and records no undo.
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: doc.clone(),
        row: 0,
        col: 1,
        text: "TAMPERED".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(h.ui()[value].text(), expected_check);
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.undo.len()),
        Some(undo_len)
    );
    assert!(
        !current_project(&h)
            .client_files
            .contains_key("strings/dat002.toml")
    );

    // The page links back to the table it is generated from.
    h.click_widget(link);
    let _ = h.render();
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Text("strings/dat001.toml".to_owned())),
        "Open Credits opens the Credits document"
    );

    // Export regenerates dat002 byte-identically from the current credits.
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let exported = export_client_map(&temp);
    assert_eq!(
        exported.get("data/dat002.edf"),
        Some(&client_source("dat002.edf")),
        "generated credits check exports byte-identically"
    );
}

#[test]
fn fb5_client_credits_check_tracks_edited_credits_on_export() {
    let Some((mut h, temp, _hooks, _project)) = load_fixture("fb5-client-credits-edit") else {
        eprintln!("skipping fb5_client_credits_check_tracks_edited_credits: test data is missing");
        return;
    };
    let credits = DocKey::Text("strings/dat005.toml".to_owned());
    // Edit a regular string table to make sure its own export is preserved.
    h.send(Msg::Document(DocumentMsg::Open(credits.clone())));
    let _ = h.render();
    let derived = DocKey::Text("strings/dat002.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(derived.clone())));
    let _ = h.render();
    let derived_value = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == derived)
        .and_then(|document| document.strings.as_ref())
        .and_then(|strings| strings.derived_value)
        .expect("derived value box");
    let call = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(call.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: call.clone(),
        row: 0,
        col: 1,
        text: "Endless Online AEO".to_owned(),
    }));
    let _ = h.render();
    let raw = eostudio_formats::edf::encode_file(&project_edf(
        &current_project(&h),
        "strings/dat001.toml",
    ))
    .expect("encode credits");
    let expected = eostudio_formats::edf::credits_check_text(&raw);
    assert_eq!(
        h.ui()[derived_value].text(),
        expected,
        "open read-only credits check refreshes when credits change"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let exported = export_client_map(&temp);
    let credits_bytes = exported.get("data/dat001.edf").expect("exported credits");
    let expected_export = eostudio_formats::edf::credits_check_text(credits_bytes);
    assert_eq!(expected_export, expected);
    assert_eq!(
        exported.get("data/dat002.edf"),
        Some(&expected.into_bytes()),
        "derived check follows the edited credits content"
    );
}

#[test]
fn fb5_client_word_filter_edits_as_a_word_list() {
    let Some((mut h, temp, _hooks, project)) = load_fixture("fb5-client-word-filter") else {
        eprintln!("skipping fb5_client_word_filter: test data is missing");
        return;
    };
    let baseline_bytes = project
        .client_files
        .get("strings/dat003.toml")
        .cloned()
        .expect("dat003 TOML");
    let baseline_words =
        eostudio_formats::edf::decode_file("dat003.edf", &client_source("dat003.edf"))
            .expect("decode source dat003")
            .lines;
    assert_eq!(baseline_words.len(), 1);
    assert!(baseline_words[0].ends_with(':'));
    let mut expected_words: Vec<String> = baseline_words[0].split(':').map(str::to_owned).collect();
    expected_words.pop();
    let word_count = expected_words.len();
    assert!(word_count > 100);

    let doc = DocKey::Text("strings/dat003.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let (grid, info, title_label, sort_button) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("word filter document");
        let strings = document.strings.as_ref().expect("strings state");
        assert_eq!(
            strings.mode,
            crate::strings_doc::StringsMode::List { delimiter: ':' }
        );
        (
            strings.grid,
            strings.info,
            strings.title_label,
            strings.sort_button,
        )
    };
    assert_eq!(h.ui()[grid].rows(), word_count);
    assert_eq!(h.ui()[grid].columns()[1].caption(), "Word");
    assert_eq!(h.ui()[grid].cell(0, 1), expected_words[0]);
    assert_eq!(h.ui()[grid].cell(1, 1), expected_words[1]);
    let detail = h.ui()[info].caption().to_owned();
    assert_eq!(detail, format!("Word list \u{00b7} {word_count} words"));
    assert!(
        !detail.to_lowercase().contains("scrambl")
            && !detail.to_lowercase().contains("variant")
            && !detail.contains("dat0"),
        "word filter header is plain: {detail}"
    );
    let hint = h.ui()[title_label].hint_text().to_owned();
    assert!(
        hint.contains("dat003.edf") && hint.to_lowercase().contains("scrambl"),
        "encoding and file name stay in the header tooltip: {hint}"
    );
    assert!(h.ui()[sort_button].is_visible());

    // Add a word, edit it, sort, remove a word, checking the persisted format.
    h.send(Msg::Strings(StringsMsg::AddLine { doc: doc.clone() }));
    let _ = h.render();
    assert_eq!(h.ui()[grid].rows(), word_count + 1);
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: doc.clone(),
        row: word_count,
        col: 1,
        text: "zznonsense".to_owned(),
    }));
    let _ = h.render();
    expected_words.push("zznonsense".to_owned());
    let parse_words = |h: &Harness<App>| -> Vec<String> {
        let project = current_project(h);
        let bytes = project
            .client_files
            .get("strings/dat003.toml")
            .expect("dat003 TOML");
        let edf = edf_project_from_toml("strings/dat003.toml", bytes).expect("parse dat003");
        let line = edf.lines.first().expect("one word list line");
        assert!(
            line.ends_with(':'),
            "words are delimiter-terminated: {line:?}"
        );
        assert!(!line.contains("\r\n"));
        let mut words: Vec<String> = line.split(':').map(str::to_owned).collect();
        words.pop();
        words
    };
    assert_eq!(parse_words(&h), expected_words);
    h.send(Msg::Strings(StringsMsg::SortWords { doc: doc.clone() }));
    let _ = h.render();
    let mut sorted = expected_words.clone();
    sorted.sort_by_key(|word| word.to_lowercase());
    assert_eq!(parse_words(&h), sorted);
    assert_eq!(h.ui()[grid].cell(0, 1), sorted[0]);
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.undo.len()),
        Some(3),
        "add, edit and sort are three undo steps"
    );

    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    h.send(Msg::Strings(StringsMsg::RemoveLine { doc: doc.clone() }));
    let _ = h.render();
    sorted.remove(0);
    assert_eq!(parse_words(&h), sorted);

    // Undo every action: the original bytes and single-line colon format return.
    for _ in 0..4 {
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
    }
    assert_eq!(
        current_project(&h).client_files.get("strings/dat003.toml"),
        Some(&baseline_bytes)
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let exported = export_client_map(&temp);
    assert_eq!(
        exported.get("data/dat003.edf"),
        Some(&client_source("dat003.edf")),
        "word filter exports byte-identically when unchanged"
    );
}

#[test]
fn fb5_client_dialog_and_ui_texts_are_multilingual_language_columns() {
    let Some((mut h, temp, _hooks, project)) = load_fixture("fb5-client-multilingual") else {
        eprintln!("skipping fb5_client_multilingual: test data is missing");
        return;
    };
    expand_tree_section(&mut h, "table:strings");
    let tree = h.app().project_tree;
    let dialog_node = h.ui()[tree]
        .find("string:strings/dat005.toml")
        .expect("Dialog Texts tree row");
    assert_eq!(h.ui()[tree].caption(dialog_node), Some("Dialog Texts"));
    let ui_node = h.ui()[tree]
        .find("string:strings/dat006.toml")
        .expect("UI Texts tree row");
    assert_eq!(h.ui()[tree].caption(ui_node), Some("UI Texts"));
    for grouped in ["dat007", "dat008", "dat009", "dat010", "dat011", "dat012"] {
        assert!(
            h.ui()[tree]
                .find(&format!("string:strings/{grouped}.toml"))
                .is_none(),
            "grouped language file {grouped} has no per-file tree row"
        );
    }

    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    assert_eq!(document_panel_title(&mut h, &dialog), "Dialog Texts");
    let (grid, info) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == dialog)
            .expect("Dialog Texts document");
        let strings = document.strings.as_ref().expect("strings state");
        (strings.grid, strings.info)
    };
    let columns = h.ui()[grid].columns().to_vec();
    assert_eq!(
        columns.len(),
        5,
        "default shows only the two chosen languages"
    );
    assert_eq!(
        columns
            .iter()
            .map(|column| column.caption())
            .collect::<Vec<_>>(),
        vec![
            "No.",
            "English Title",
            "English Message",
            "Dutch Title",
            "Dutch Message",
        ]
    );
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: dialog.clone(),
        checked: true,
    }));
    let _ = h.render();
    let columns = h.ui()[grid].columns().to_vec();
    assert_eq!(columns.len(), 9, "No. plus Title/Message per language");
    assert_eq!(
        columns
            .iter()
            .map(|column| column.caption())
            .collect::<Vec<_>>(),
        vec![
            "No.",
            "English Title",
            "English Message",
            "Dutch Title",
            "Dutch Message",
            "Swedish Title",
            "Swedish Message",
            "Portuguese Title",
            "Portuguese Message"
        ]
    );
    assert_eq!(h.ui()[grid].rows(), 138, "one row per dialog pair");
    let english = project_edf(&project, "strings/dat005.toml");
    let dutch = project_edf(&project, "strings/dat007.toml");
    let swedish = project_edf(&project, "strings/dat009.toml");
    let portuguese = project_edf(&project, "strings/dat011.toml");
    assert_eq!(h.ui()[grid].cell(0, 0), "1");
    assert_eq!(h.ui()[grid].cell(0, 1), english.lines[0]);
    assert_eq!(h.ui()[grid].cell(0, 2), english.lines[1]);
    assert_eq!(h.ui()[grid].cell(0, 3), dutch.lines[0]);
    assert_eq!(h.ui()[grid].cell(0, 4), dutch.lines[1]);
    assert_eq!(h.ui()[grid].cell(0, 5), swedish.lines[0]);
    assert_eq!(h.ui()[grid].cell(0, 6), swedish.lines[1]);
    assert_eq!(h.ui()[grid].cell(0, 7), portuguese.lines[0]);
    assert_eq!(h.ui()[grid].cell(0, 8), portuguese.lines[1]);
    assert_eq!(h.ui()[grid].cell(0, 1), "Server busy");
    assert_eq!(h.ui()[grid].cell(0, 3), "Server bezet");
    let detail = h.ui()[info].caption().to_owned();
    assert_eq!(
        detail,
        "Dialog texts \u{00b7} 4 languages \u{00b7} 138 dialogs"
    );
    let widths: Vec<i32> = h.ui()[grid]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .collect();
    assert_eq!(widths[0], 58, "No. column is narrow");
    let min = *widths[1..].iter().min().expect("language widths");
    let max = *widths[1..].iter().max().expect("language widths");
    assert!(
        max - min <= 1,
        "language columns share the width evenly: {widths:?}"
    );
    // Long cells ellipsize but the grid tooltip carries the full text of the
    // selected cell. The shipped EDF tables have no embedded line breaks, so
    // each entry is one grid row and the single-line cell editor is exact.
    let (long_line, long_text) = english
        .lines
        .iter()
        .enumerate()
        .max_by_key(|(_, line)| line.chars().count())
        .map(|(line, text)| (line, text.clone()))
        .expect("longest dialog line");
    assert!(long_text.chars().count() > 30);
    let long_row = long_line / 2;
    let long_col = 1 + long_line % 2;
    h.ui()[grid].select(Some((long_row, long_col)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: long_row,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[grid].hint_text(), long_text);
    let (source_title_editor, source_editor) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == dialog)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| (strings.source_title_editor, strings.source_editor))
        .expect("source editors");
    if long_line % 2 == 0 {
        assert_eq!(
            h.ui()[source_title_editor].text(),
            long_text,
            "translator view shows the full source title"
        );
    } else {
        assert_eq!(
            h.ui()[source_editor].text(),
            long_text,
            "translator view shows the full source message"
        );
    }
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: 0,
    }));
    let _ = h.render();

    // Editing the Dutch title cell writes only the Dutch file.
    let english_before = current_project(&h)
        .client_files
        .get("strings/dat005.toml")
        .cloned()
        .expect("English file");
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: dialog.clone(),
        row: 0,
        col: 3,
        text: "Server bezet!".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat007.toml").lines[0],
        "Server bezet!"
    );
    assert_eq!(
        current_project(&h).client_files.get("strings/dat005.toml"),
        Some(&english_before),
        "editing Dutch leaves English untouched"
    );
    assert_eq!(h.ui()[grid].cell(0, 3), "Server bezet!");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat007.toml").lines[0],
        dutch.lines[0]
    );
    // Editing the Dutch message cell changes the next line of the same file.
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: dialog.clone(),
        row: 0,
        col: 4,
        text: "Probeer het later opnieuw.".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat007.toml").lines[1],
        "Probeer het later opnieuw."
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // UI texts is its own group with the same schema-defined language columns.
    let ui = DocKey::Text("strings/dat006.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(ui.clone())));
    let _ = h.render();
    assert_eq!(document_panel_title(&mut h, &ui), "UI Texts");
    let ui_grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == ui)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("UI Texts grid");
    assert_eq!(h.ui()[ui_grid].rows(), 434);
    assert_eq!(
        h.ui()[ui_grid]
            .columns()
            .iter()
            .map(|column| column.caption())
            .collect::<Vec<_>>(),
        vec!["No.", "English", "Dutch"]
    );
    assert_eq!(h.ui()[ui_grid].cell(0, 1), "Exit game and go back to menu");
    assert_eq!(
        h.ui()[ui_grid].cell(0, 2),
        "Spel verlaten en terug naar menu"
    );
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: ui.clone(),
        checked: true,
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[ui_grid]
            .columns()
            .iter()
            .map(|column| column.caption())
            .collect::<Vec<_>>(),
        vec!["No.", "English", "Dutch", "Swedish", "Portuguese"]
    );
    let ui_info = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == ui)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.info)
        .expect("UI Texts header");
    assert_eq!(
        h.ui()[ui_info].caption(),
        "UI texts \u{00b7} 4 languages \u{00b7} 434 texts"
    );
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let exported = export_client_map(&temp);
    assert_eq!(
        exported.get("data/dat007.edf"),
        Some(&client_source("dat007.edf"))
    );
}

#[test]
fn fb5_client_multilingual_missing_entries_show_empty_and_edit_creates_line() {
    let Some((mut h, _temp, _hooks, _project)) =
        load_fixture_with("fb5-client-missing-language", |project| {
            let file = "strings/dat007.toml";
            let bytes = project.client_files.get(file).cloned().expect("Dutch file");
            let mut edf = edf_project_from_toml(file, &bytes).expect("parse Dutch");
            edf.lines.pop();
            let shortened = edf_project_to_toml(&edf).expect("serialize Dutch");
            project.insert_client_file(file.to_owned(), shortened);
        })
    else {
        eprintln!("skipping fb5_client_multilingual_missing: test data is missing");
        return;
    };
    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == dialog)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("Dialog grid");
    assert_eq!(h.ui()[grid].rows(), 138);
    assert!(
        !h.ui()[grid].cell(137, 1).is_empty() && !h.ui()[grid].cell(137, 2).is_empty(),
        "English dialog title and message exist"
    );
    assert!(
        !h.ui()[grid].cell(137, 3).is_empty(),
        "Dutch dialog title exists"
    );
    assert_eq!(
        h.ui()[grid].cell(137, 4),
        "",
        "missing Dutch message shows empty"
    );
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: dialog,
        row: 137,
        col: 4,
        text: "Aangevuld".to_owned(),
    }));
    let _ = h.render();
    let dutch = project_edf(&current_project(&h), "strings/dat007.toml");
    assert_eq!(dutch.lines.len(), 276);
    assert_eq!(dutch.lines[275], "Aangevuld");
}

#[test]
fn fb5_client_string_schema_drives_group_title_and_languages() {
    let Some((mut h, _temp, _hooks, _project)) =
        load_fixture_with("fb5-client-schema-driven", |project| {
            let source = eostudio_core::schema::presets::string_schema_source("0.0.28")
                .replace("title = \"Dialog Texts\"", "title = \"Gesprekken\"")
                .replace(
                    "language = \"Dutch\"\nfile = \"dat007\"",
                    "language = \"Nederlands\"\nfile = \"dat007\"",
                );
            let parsed = eostudio_core::schema::Schema::parse("schema/strings.toml", &source, &[])
                .expect("modified string schema parses");
            project.string_schema = parsed.strings.expect("string tables and groups");
            project
                .schema_files
                .insert("strings".to_owned(), source.into_bytes());
        })
    else {
        eprintln!("skipping fb5_client_schema_drives: test data is missing");
        return;
    };
    expand_tree_section(&mut h, "table:strings");
    let tree = h.app().project_tree;
    let node = h.ui()[tree]
        .find("string:strings/dat005.toml")
        .expect("group tree row");
    assert_eq!(h.ui()[tree].caption(node), Some("Gesprekken"));

    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    assert_eq!(document_panel_title(&mut h, &dialog), "Gesprekken");
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == dialog)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("dialog grid");
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: dialog.clone(),
        checked: true,
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.caption())
            .collect::<Vec<_>>(),
        vec![
            "No.",
            "English Title",
            "English Message",
            "Nederlands Title",
            "Nederlands Message",
            "Swedish Title",
            "Swedish Message",
            "Portuguese Title",
            "Portuguese Message"
        ],
        "group title, layout and language names come from schema/strings.toml"
    );
}

#[test]
fn fb5_words_headers_and_tree_captions_have_no_jargon_and_keep_it_in_tooltip() {
    let Some((mut h, _temp, _hooks, project)) = load_fixture("fb5-words-headers") else {
        eprintln!("skipping fb5_words_headers_tree: test data is missing");
        return;
    };
    expand_tree_section(&mut h, "table:strings");
    let tree = h.app().project_tree;
    let section_node = h.ui()[tree]
        .find("table:strings")
        .expect("Client Strings tree section");
    let main_children = h.ui()[tree]
        .children(section_node)
        .expect("Client Strings children")
        .to_vec();
    let captions: Vec<String> = main_children
        .iter()
        .map(|node| h.ui()[tree].caption(*node).unwrap_or("").to_owned())
        .collect();
    for expected in [
        "Credits",
        "Word Filter",
        "Song Names",
        "Dialog Texts",
        "UI Texts",
    ] {
        assert!(
            captions.iter().any(|caption| caption == expected),
            "Client Strings tree shows {expected}: {captions:?}"
        );
    }
    assert!(
        !captions.iter().any(|caption| caption == "Credits Check"),
        "generated Credits Check is nested under Credits, not a main row"
    );
    for caption in &captions {
        let lower = caption.to_lowercase();
        assert!(
            !lower.contains("dat0")
                && !lower.contains("strings/")
                && !lower.contains(".toml")
                && !lower.contains('_'),
            "tree caption is plain: {caption:?}"
        );
    }
    let credits_node = main_children
        .iter()
        .copied()
        .find(|node| h.ui()[tree].caption(*node) == Some("Credits"))
        .expect("Credits row");
    h.send(Msg::Tree(TreeMsg::Expand(credits_node)));
    let _ = h.render();
    let child_nodes = h.ui()[tree]
        .children(credits_node)
        .expect("Credits children")
        .to_vec();
    let child_captions: Vec<String> = child_nodes
        .iter()
        .map(|node| h.ui()[tree].caption(*node).unwrap_or("").to_owned())
        .collect();
    assert_eq!(child_captions, vec!["Credits Check"]);

    let mut docs: BTreeSet<String> = BTreeSet::new();
    for table in &project.string_schema.tables {
        if project.string_schema.group_for_file(&table.file).is_none() {
            docs.insert(format!("strings/{}.toml", table.file));
        }
    }
    for group in &project.string_schema.groups {
        if let Some(first) = group.columns.first() {
            docs.insert(format!("strings/{}.toml", first.file));
        }
    }
    let expected_detail = |doc: &str| -> Option<&'static str> {
        match doc {
            "strings/dat001.toml" => Some("Text lines \u{00b7} 28 lines"),
            "strings/dat003.toml" => Some("Word list \u{00b7} 164 words"),
            "strings/dat005.toml" => Some("Dialog texts \u{00b7} 4 languages \u{00b7} 138 dialogs"),
            "strings/dat006.toml" => Some("UI texts \u{00b7} 4 languages \u{00b7} 434 texts"),
            _ => None,
        }
    };
    for file in &docs {
        let doc = DocKey::Text(file.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let (title_label, info, grid) = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .expect("string document open");
            let strings = document.strings.as_ref().expect("strings state");
            (strings.title_label, strings.info, strings.grid)
        };
        let panel_title = document_panel_title(&mut h, &doc);
        let title = h.ui()[title_label].caption().to_owned();
        let detail = h.ui()[info].caption().to_owned();
        let visible = format!("{panel_title}\n{title}\n{detail}").to_lowercase();
        for needle in [
            "scrambl", "variant", "dat0", "strings/", ".toml", "encoding",
        ] {
            assert!(
                !visible.contains(needle),
                "{file}: visible header contains {needle:?}: {visible:?}"
            );
        }
        let hint = h.ui()[title_label].hint_text().to_owned();
        assert!(
            hint.contains("dat0")
                && (hint.to_lowercase().contains("plain text")
                    || hint.to_lowercase().contains("scrambled")),
            "{file}: header tooltip keeps the file name and encoding: {hint}"
        );
        if let Some(expected) = expected_detail(file) {
            assert_eq!(detail, expected, "{file} detail line");
        }
        assert!(h.ui()[grid].is_visible() || file == "strings/dat002.toml");
    }
    m47_v1_close_all_docs(&mut h);

    // Every help page header uses a plain display title and plain detail line.
    for (file, stem) in crate::help_doc::help_pages(&project) {
        let doc = DocKey::Text(file.clone());
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        let _ = h.render();
        let (title_label, info, panel) = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == DocKey::Text(file.clone()))
                .expect("help document open");
            let help = document.help.as_ref().expect("help state");
            (help.title_label, help.info, document.panel)
        };
        let title = h.ui()[title_label].caption().to_owned();
        let detail = h.ui()[info].caption().to_owned();
        assert_eq!(title, crate::display::help_page_title(&stem));
        let visible = format!("{}\n{title}\n{detail}", h.ui()[panel].title()).to_lowercase();
        for needle in ["help/", ".txt", "dat0", "scrambl", "variant", "encoding"] {
            assert!(
                !visible.contains(needle),
                "{file}: help header contains {needle:?}: {visible:?}"
            );
        }
        assert!(
            detail.contains("Help page") && detail.contains("preview matches the game window"),
            "{file}: plain help detail: {detail}"
        );
        m47_v1_close_all_docs(&mut h);
    }
}

#[test]
fn fb5_words_string_data_has_no_embedded_line_breaks() {
    if eostudio_testdata::client().is_none() {
        eprintln!(
            "skipping fb5_words_string_data_has_no_embedded_line_breaks: test data is missing"
        );
        return;
    }
    let mut checked = 0;
    for number in 1..=12 {
        let name = format!("dat{number:03}.edf");
        let decoded = eostudio_formats::edf::decode_file(&name, &client_source(&name))
            .unwrap_or_else(|error| panic!("decode {name}: {error}"));
        for (index, line) in decoded.lines.iter().enumerate() {
            assert!(
                !line.contains('\n') && !line.contains('\r'),
                "{name} line {} has an embedded line break: {line:?}",
                index + 1
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 12, "checked every shipped EDF table");
}

#[test]
fn fb5_client_string_screenshots() {
    for (width, height, suffix) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let label = format!("fb5-client-shots-{suffix}");
        let Some((mut h, _temp, _hooks, _project)) = load_fixture_at(&label, width, height) else {
            eprintln!("skipping fb5_client_string_screenshots: test data is missing");
            return;
        };
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();

        expand_tree_section(&mut h, "table:strings");
        let tree = h.app().project_tree;
        if let Some(credits_node) = h.ui()[tree].find("string:strings/dat001.toml") {
            h.send(Msg::Tree(TreeMsg::Expand(credits_node)));
        }
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w9-strings-tree-{suffix}.png"));

        let credits = DocKey::Text("strings/dat001.toml".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(credits)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w9-strings-credits-{suffix}.png"));

        let credits_check = DocKey::Text("strings/dat002.toml".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(credits_check)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w9-strings-credits-check-{suffix}.png"));

        let word_filter = DocKey::Text("strings/dat003.toml".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(word_filter)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w9-strings-word-filter-{suffix}.png"));

        let song_names = DocKey::Text("strings/dat004.toml".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(song_names)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w9-strings-song-names-{suffix}.png"));

        let dialog = DocKey::Text("strings/dat005.toml".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(dialog)));
        let _ = h.render();
        let grid = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::Text("strings/dat005.toml".to_owned()))
            .and_then(|document| document.strings.as_ref())
            .map(|strings| strings.grid)
            .expect("dialog grid");
        let column_widths: Vec<i32> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        assert_eq!(
            column_widths.len(),
            5,
            "No. plus the two chosen language columns"
        );
        assert_eq!(column_widths[0], 58, "No. column is compact");
        assert!(
            column_widths[1..].iter().all(|width_col| *width_col >= 80),
            "language columns fit at {width}x{height}: {column_widths:?}"
        );
        let min_width = *column_widths[1..].iter().min().expect("language widths");
        let max_width = *column_widths[1..].iter().max().expect("language widths");
        assert!(
            max_width - min_width <= 1,
            "language columns share width evenly at {width}x{height}: {column_widths:?}"
        );
        save_app_screenshot(&mut h, &format!("w9-strings-dialog-texts-{suffix}.png"));

        let ui = DocKey::Text("strings/dat006.toml".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(ui)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w9-strings-ui-texts-{suffix}.png"));
    }
}

#[test]
fn w9_strings_toolbars_and_grid_look_are_consistent() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("w9-strings-toolbar") else {
        eprintln!(
            "skipping w9_strings_toolbars_and_grid_look_are_consistent: test data is missing"
        );
        return;
    };
    let cases = [
        ("strings/dat001.toml", "No.", "Add Line", 2, false, false),
        ("strings/dat003.toml", "No.", "Add Word", 2, true, false),
        ("strings/dat004.toml", "No.", "Add at End", 2, false, true),
        ("strings/dat005.toml", "No.", "Add at End", 5, false, true),
        ("strings/dat006.toml", "No.", "Add at End", 3, false, true),
    ];
    for (file, first_caption, add_caption, column_count, has_sort, indexed) in cases {
        let doc = DocKey::Text(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let grid = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .map(|strings| strings.grid)
            .expect("strings grid");
        let columns = h.ui()[grid].columns().to_vec();
        assert_eq!(columns.len(), column_count, "{file}: columns");
        assert_eq!(columns[0].caption(), first_caption, "{file}: number column");
        assert_eq!(
            h.ui()[grid].get_row_height(0),
            crate::list_style::TEXT_ROW_HEIGHT,
            "{file}: one single-line row height across list documents"
        );
        let expected: &[&str] = if indexed {
            &[add_caption, "Clear"]
        } else {
            &[
                add_caption,
                "Insert Above",
                "Remove",
                "Move Up",
                "Move Down",
            ]
        };
        for caption in expected {
            assert!(
                button_with_caption(&mut h, caption).is_some(),
                "{file}: visible {caption} button"
            );
        }
        for caption in ["Insert Above", "Remove", "Move Up", "Move Down", "Clear"] {
            if !expected.contains(&caption) {
                assert!(
                    button_with_caption(&mut h, caption).is_none(),
                    "{file}: {caption} button is not shown"
                );
            }
        }
        assert_eq!(
            button_with_caption(&mut h, "Sort").is_some(),
            has_sort,
            "{file}: Sort only on the word filter"
        );
        // No indicator/row-header column: single-text grids give the text column
        // the full remaining width instead of reserving a 22 px marker strip.
        if column_count == 2 && file != "strings/dat003.toml" {
            let rect = h.widget_rect(grid).expect("grid visible");
            let text_width = columns[1].get_width();
            assert!(
                text_width >= rect.width - 58 - 32,
                "{file}: text column fills the grid without an indicator strip: {text_width} in {}",
                rect.width
            );
        }
    }
    // The detail pane is present below each editable grid and hidden on generated pages.
    let derived = DocKey::Text("strings/dat002.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(derived.clone())));
    let _ = h.render();
    let detail_group = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == derived)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.detail_group)
        .expect("derived doc");
    assert!(!h.ui()[detail_group].is_visible());
}

#[test]
fn w9_grouped_rows_add_and_clear_are_single_undo_steps() {
    let Some((mut h, _temp, _hooks, project)) = load_fixture("w9-strings-group-rows") else {
        eprintln!(
            "skipping w9_grouped_rows_add_and_clear_are_single_undo_steps: test data is missing"
        );
        return;
    };
    let files = [
        "strings/dat005.toml",
        "strings/dat007.toml",
        "strings/dat009.toml",
        "strings/dat011.toml",
    ];
    let baseline: BTreeMap<&str, Vec<u8>> = files
        .iter()
        .map(|file| {
            (
                *file,
                project
                    .client_files
                    .get(*file)
                    .cloned()
                    .expect("baseline dialog file"),
            )
        })
        .collect();
    let baseline_lines: Vec<Vec<String>> = files
        .iter()
        .map(|file| project_edf(&project, file).lines)
        .collect();
    let doc = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("dialog grid");
    let undo_len = |h: &Harness<App>| -> usize {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.undo.len())
            .unwrap_or(0)
    };
    let undo_cursor = |h: &Harness<App>| -> usize {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.undo.cursor())
            .unwrap_or(0)
    };
    let files_match = |h: &Harness<App>, expected: &BTreeMap<&str, Vec<u8>>| -> bool {
        let project = current_project(h);
        expected
            .iter()
            .all(|(file, bytes)| project.client_files.get(*file) == Some(bytes))
    };

    // Add at End appends a blank title/message pair to every language file as one step.
    h.send(Msg::Strings(StringsMsg::AddLine { doc: doc.clone() }));
    let _ = h.render();
    let after_add = current_project(&h);
    for (file, lines) in files.iter().zip(&baseline_lines) {
        let updated = project_edf(&after_add, file).lines;
        assert_eq!(updated.len(), lines.len() + 2, "{file}: added dialog pair");
        assert_eq!(&updated[lines.len()..], &["".to_owned(), "".to_owned()]);
    }
    assert_eq!(h.ui()[grid].rows(), 139);
    assert_eq!(undo_len(&h), 1, "Add at End is one undo step");
    assert_eq!(undo_cursor(&h), 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(files_match(&h, &baseline), "undo Add restores every file");
    assert_eq!(undo_cursor(&h), 0);

    // Indexed rows refuse insert, move and remove: nothing changes and no undo step appears.
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 1,
    }));
    h.send(Msg::Strings(StringsMsg::InsertLine { doc: doc.clone() }));
    h.send(Msg::Strings(StringsMsg::MoveLine {
        doc: doc.clone(),
        delta: 1,
    }));
    h.send(Msg::Strings(StringsMsg::RemoveLine { doc: doc.clone() }));
    let _ = h.render();
    assert!(
        files_match(&h, &baseline),
        "refused row edits change nothing"
    );
    assert_eq!(undo_cursor(&h), 0, "refused row edits add no undo step");

    // Clear empties every language cell of the selected dialog without removing lines.
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    h.send(Msg::Strings(StringsMsg::Clear { doc: doc.clone() }));
    let _ = h.render();
    let after_clear = current_project(&h);
    for (file, lines) in files.iter().zip(&baseline_lines) {
        let updated = project_edf(&after_clear, file).lines;
        assert_eq!(updated.len(), lines.len(), "{file}: cleared dialog stays");
        assert_eq!(&updated[..2], &["".to_owned(), "".to_owned()]);
        assert_eq!(&updated[2..], &lines[2..]);
    }
    assert_eq!(h.ui()[grid].rows(), 138);
    assert_eq!(undo_len(&h), 1, "Clear is one undo step");
    assert_eq!(undo_cursor(&h), 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(files_match(&h, &baseline), "undo Clear restores every file");

    // UI Texts keeps one line per row: Add at End and Clear still touch all four files in one step.
    let ui_files = [
        "strings/dat006.toml",
        "strings/dat008.toml",
        "strings/dat010.toml",
        "strings/dat012.toml",
    ];
    let ui_baseline: BTreeMap<&str, Vec<u8>> = ui_files
        .iter()
        .map(|file| {
            (
                *file,
                project
                    .client_files
                    .get(*file)
                    .cloned()
                    .expect("baseline UI file"),
            )
        })
        .collect();
    let ui_lines: Vec<Vec<String>> = ui_files
        .iter()
        .map(|file| project_edf(&project, file).lines)
        .collect();
    let ui = DocKey::Text("strings/dat006.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(ui.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::AddLine { doc: ui.clone() }));
    let _ = h.render();
    let after_add = current_project(&h);
    for (file, lines) in ui_files.iter().zip(&ui_lines) {
        let updated = project_edf(&after_add, file).lines;
        assert_eq!(updated.len(), lines.len() + 1, "{file}: added UI text");
        assert_eq!(updated.last().map(String::as_str), Some(""));
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        ui_baseline
            .iter()
            .all(|(file, bytes)| current_project(&h).client_files.get(*file) == Some(bytes)),
        "undo UI Add restores every language file"
    );
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: ui.clone(),
        row: 0,
    }));
    h.send(Msg::Strings(StringsMsg::Clear { doc: ui.clone() }));
    let _ = h.render();
    let after_clear = current_project(&h);
    for (file, lines) in ui_files.iter().zip(&ui_lines) {
        let updated = project_edf(&after_clear, file).lines;
        assert_eq!(updated.len(), lines.len(), "{file}: cleared UI text stays");
        assert_eq!(updated[0], "");
        assert_eq!(&updated[1..], &lines[1..]);
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(
        ui_baseline
            .iter()
            .all(|(file, bytes)| current_project(&h).client_files.get(*file) == Some(bytes)),
        "undo UI Clear restores every language file"
    );
}

#[test]
fn w9_detail_pane_edits_full_text_and_refuses_invalid_input() {
    let Some((mut h, _temp, _hooks, project)) = load_fixture("w9-strings-detail") else {
        eprintln!(
            "skipping w9_detail_pane_edits_full_text_and_refuses_invalid_input: test data is missing"
        );
        return;
    };
    let doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let (grid, detail_editor, detail_group, detail_error) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .expect("strings doc");
        (
            strings.grid,
            strings.detail_editor,
            strings.detail_group,
            strings.detail_error,
        )
    };
    let credits = project_edf(&project, "strings/dat001.toml");
    let (long_index, long_text) = credits
        .lines
        .iter()
        .enumerate()
        .max_by_key(|(_, line)| line.chars().count())
        .map(|(index, line)| (index, line.clone()))
        .expect("longest credit line");
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: long_index,
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[detail_group].caption(),
        format!("Line {}", long_index + 1),
        "the selected line number is the detail group caption, not a label over it"
    );
    assert_eq!(h.ui()[detail_editor].text(), long_text);
    assert_eq!(h.ui()[detail_error].caption(), "");

    // Typing in the detail editor coalesces by word, not letter or session.
    let edited = "Edited full credit text";
    let mut text = String::new();
    for ch in edited.chars() {
        text.push(ch);
        h.send(Msg::Strings(StringsMsg::DetailChanged {
            doc: doc.clone(),
            text: text.clone(),
        }));
        let _ = h.render();
    }
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat001.toml").lines[long_index],
        edited
    );
    let (len, cursor) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .map(|document| (document.undo.len(), document.undo.cursor()))
        .expect("doc");
    assert_eq!(
        (len, cursor),
        (5, 5),
        "the first replacement and each typed word are undo steps"
    );
    assert_eq!(h.ui()[detail_editor].text(), edited);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat001.toml").lines[long_index],
        "Edited full credit ",
        "one undo removes the last word only"
    );
    for _ in 0..4 {
        h.send(Msg::Menu(MenuMsg::Undo));
    }
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat001.toml").lines[long_index],
        long_text
    );

    // Unencodable text and line breaks are refused with a plain inline message.
    let baseline_line =
        project_edf(&current_project(&h), "strings/dat001.toml").lines[long_index].clone();
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: doc.clone(),
        text: "Not allowed: 世界".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat001.toml").lines[long_index],
        baseline_line,
        "unencodable text is refused"
    );
    let message = h.ui()[detail_error].caption().to_owned();
    assert!(
        message.contains("can't display") && message.contains('世'),
        "plain inline encoding message: {message}"
    );
    assert!(h.ui()[detail_error].is_visible() || !message.is_empty());
    assert_eq!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.undo.cursor()),
        Some(0),
        "refused edit records no undo step"
    );
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: doc.clone(),
        text: "line\nbreak".to_owned(),
    }));
    let _ = h.render();
    assert!(
        h.ui()[detail_error].caption().contains("line breaks"),
        "line break message: {}",
        h.ui()[detail_error].caption()
    );
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: doc.clone(),
        text: "Fixed credit text".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[detail_error].caption(),
        "",
        "valid edit clears the message"
    );
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat001.toml").lines[long_index],
        "Fixed credit text"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Grid cell edits use the same refusal and keep the old cell visible.
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: doc.clone(),
        row: 0,
        col: 1,
        text: "Bad 世界".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(h.ui()[grid].cell(0, 1), credits.lines[0]);
    assert!(h.ui()[detail_error].caption().contains("can't display"));

    // Word Filter refuses ':' inside a word, from both the grid and detail editor.
    let filter = DocKey::Text("strings/dat003.toml".to_owned());
    let filter_baseline = current_project(&h)
        .client_files
        .get("strings/dat003.toml")
        .cloned()
        .expect("dat003");
    h.send(Msg::Document(DocumentMsg::Open(filter.clone())));
    let _ = h.render();
    let (filter_grid, filter_detail, filter_detail_group, filter_error) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == filter)
            .and_then(|document| document.strings.as_ref())
            .expect("word filter doc");
        (
            strings.grid,
            strings.detail_editor,
            strings.detail_group,
            strings.detail_error,
        )
    };
    let first_word = h.ui()[filter_grid].cell(0, 1);
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: filter.clone(),
        row: 0,
        col: 1,
        text: "bad:word".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        current_project(&h).client_files.get("strings/dat003.toml"),
        Some(&filter_baseline),
        "colon edit is refused"
    );
    assert_eq!(h.ui()[filter_grid].cell(0, 1), first_word);
    let message = h.ui()[filter_error].caption().to_owned();
    assert!(
        message.contains("can't contain ':'") && message.contains("one word"),
        "plain inline delimiter message: {message}"
    );
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: filter.clone(),
        row: 0,
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[filter_detail_group].caption(),
        "Word 1",
        "the selected word number is the detail group caption, not a label over it"
    );
    let original_detail = h.ui()[filter_detail].text().to_owned();
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: filter.clone(),
        text: "another:bad".to_owned(),
    }));
    let _ = h.render();
    assert!(h.ui()[filter_error].caption().contains("can't contain ':'"));
    assert_eq!(
        current_project(&h).client_files.get("strings/dat003.toml"),
        Some(&filter_baseline)
    );
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: filter.clone(),
        text: "cleanword".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(h.ui()[filter_error].caption(), "");
    assert_eq!(
        h.ui()[filter_grid].cell(0, 1),
        "cleanword",
        "original word {original_detail} edited"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        current_project(&h).client_files.get("strings/dat003.toml"),
        Some(&filter_baseline)
    );

    // Dialog Texts: selecting a message cell shows and edits the second EDF line.
    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    let (dialog_grid, dialog_detail, dialog_error, dialog_editor) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == dialog)
            .and_then(|document| document.strings.as_ref())
            .expect("dialog doc");
        (
            strings.grid,
            strings.detail_editor,
            strings.detail_error,
            strings.detail_editor,
        )
    };
    let english = project_edf(&current_project(&h), "strings/dat005.toml");
    h.send(Msg::Strings(StringsMsg::TargetLanguage {
        doc: dialog.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.ui()[dialog_grid].select(Some((0, 2)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: 0,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[dialog_detail].text(), english.lines[1]);
    assert_eq!(h.ui()[dialog_error].caption(), "");
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: dialog.clone(),
        row: 0,
        col: 2,
        text: "Bad 世界".to_owned(),
    }));
    let _ = h.render();
    assert!(h.ui()[dialog_error].caption().contains("can't display"));
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat005.toml").lines[1],
        english.lines[1]
    );
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: dialog.clone(),
        text: "Updated dialog message".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat005.toml").lines[1],
        "Updated dialog message"
    );
    assert_eq!(h.ui()[dialog_editor].text(), "Updated dialog message");
}

#[test]
fn w9_strings_problems_report_existing_unencodable_text_and_bad_words() {
    let Some((h, _temp, _hooks, _project)) = load_fixture_with("w9-strings-problems", |project| {
        let file = "strings/dat001.toml";
        let bytes = project.client_files.get(file).cloned().expect("dat001");
        let mut edf = edf_project_from_toml(file, &bytes).expect("parse dat001");
        edf.lines[0] = "Bad 世界".to_owned();
        let bytes = edf_project_to_toml(&edf).expect("serialize dat001");
        project.insert_client_file(file.to_owned(), bytes);
        let file = "strings/dat003.toml";
        let bytes = project.client_files.get(file).cloned().expect("dat003");
        let mut edf = edf_project_from_toml(file, &bytes).expect("parse dat003");
        edf.lines = vec!["good::bad:".to_owned()];
        let bytes = edf_project_to_toml(&edf).expect("serialize dat003");
        project.insert_client_file(file.to_owned(), bytes);
    }) else {
        eprintln!(
            "skipping w9_strings_problems_report_existing_unencodable_text_and_bad_words: test data is missing"
        );
        return;
    };
    let open = h.app().open.as_ref().expect("open project");
    let problems = eostudio_core::validate::validate(&open.project, &open.refs);
    assert!(
        problems.iter().any(|problem| {
            problem.code == eostudio_core::validate::STRING_ENCODING
                && matches!(
                    &problem.location,
                    eostudio_core::validate::Location::File { path }
                        if path.starts_with("client/strings/dat001.toml:1")
                )
                && problem.message.contains('世')
        }),
        "existing unencodable string text is a Problem: {problems:?}"
    );
    assert!(
        problems.iter().any(|problem| {
            problem.code == eostudio_core::validate::WORD_FILTER_DELIMITER
                && matches!(
                    &problem.location,
                    eostudio_core::validate::Location::File { path }
                        if path.starts_with("client/strings/dat003.toml:1")
                )
        }),
        "existing empty Word Filter entry is a Problem: {problems:?}"
    );
    // The Problems panel labels both findings in plain language.
    let encoding = problems
        .iter()
        .find(|problem| problem.code == eostudio_core::validate::STRING_ENCODING)
        .expect("encoding problem");
    assert_eq!(
        crate::display::problem_category(encoding.code),
        "Text not supported"
    );
    assert_eq!(
        crate::display::problem_location(Some(&open.project), encoding),
        "Credits \u{00b7} Line 1"
    );
}

#[test]
fn w6_strings_grid_edit_menu_clipboard_copy_cut_paste_delete() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("w6-strings-clipboard") else {
        eprintln!("skipping w6_strings_grid_edit_menu_clipboard: test data missing");
        return;
    };
    let doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("dat001 grid");
    let total = h.ui()[grid].rows();
    assert!(total > 3);
    let (clip_row, line_one) = (1..total)
        .find_map(|row| {
            let text = h.ui()[grid].cell(row, 1);
            (!text.is_empty()).then_some((row, text))
        })
        .expect("a non-empty credit line");
    let next_row = clip_row + 1;
    let next_text = h.ui()[grid].cell(next_row, 1);

    h.focus_widget(grid);
    h.ui()[grid].select(Some((clip_row, 1)));
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    assert_eq!(
        h.clipboard(),
        line_one,
        "Copy copies the selected string line"
    );

    h.send(Msg::Menu(MenuMsg::Delete));
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].rows(),
        total - 1,
        "Delete removes one string line"
    );
    assert_eq!(h.ui()[grid].cell(clip_row, 1), next_text);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(h.ui()[grid].rows(), total);
    assert_eq!(h.ui()[grid].cell(clip_row, 1), line_one);

    h.ui()[grid].select(Some((clip_row - 1, 1)));
    assert!(h.has_focus(grid), "strings grid keeps focus after undo");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].rows(),
        total + 1,
        "Paste inserts a string line"
    );
    assert_eq!(h.ui()[grid].cell(clip_row, 1), line_one);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(h.ui()[grid].rows(), total);

    h.ui()[grid].select(Some((clip_row, 1)));
    h.send(Msg::Menu(MenuMsg::Cut));
    let _ = h.render();
    assert_eq!(
        h.clipboard(),
        line_one,
        "Cut copies the selected string line"
    );
    assert_eq!(
        h.ui()[grid].rows(),
        total - 1,
        "Cut removes the selected string line"
    );
    assert_eq!(h.ui()[grid].cell(clip_row, 1), next_text);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(h.ui()[grid].rows(), total);
    assert_eq!(h.ui()[grid].cell(clip_row, 1), line_one);
}

#[test]
fn r2_content_indexed_tables_offer_only_add_at_end_and_clear() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-content-indexed-toolbar") else {
        eprintln!(
            "skipping r2_content_indexed_tables_offer_only_add_at_end_and_clear: test data is missing"
        );
        return;
    };
    for file in [
        "strings/dat004.toml",
        "strings/dat005.toml",
        "strings/dat006.toml",
    ] {
        m47_v1_close_all_docs(&mut h);
        let doc = DocKey::Text(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        assert!(
            button_with_caption(&mut h, "Add at End").is_some(),
            "{file}: Add at End button"
        );
        assert!(
            button_with_caption(&mut h, "Clear").is_some(),
            "{file}: Clear button"
        );
        for caption in ["Insert Above", "Remove", "Move Up", "Move Down"] {
            assert!(
                button_with_caption(&mut h, caption).is_none(),
                "{file}: {caption} must not be offered"
            );
        }
        let before = h
            .app()
            .open
            .as_ref()
            .expect("open project")
            .project
            .client_files
            .clone();
        h.send(Msg::Strings(StringsMsg::SelectLine {
            doc: doc.clone(),
            row: 1,
        }));
        h.send(Msg::Strings(StringsMsg::InsertLine { doc: doc.clone() }));
        h.send(Msg::Strings(StringsMsg::MoveLine {
            doc: doc.clone(),
            delta: 1,
        }));
        h.send(Msg::Strings(StringsMsg::RemoveLine { doc: doc.clone() }));
        let _ = h.render();
        let after = &h
            .app()
            .open
            .as_ref()
            .expect("open project")
            .project
            .client_files;
        assert_eq!(
            after, &before,
            "{file}: insert, move and remove must leave the files unchanged"
        );
    }
    for file in ["strings/dat001.toml", "strings/dat003.toml"] {
        m47_v1_close_all_docs(&mut h);
        let doc = DocKey::Text(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        let _ = h.render();
        for caption in ["Insert Above", "Remove", "Move Up", "Move Down"] {
            assert!(
                button_with_caption(&mut h, caption).is_some(),
                "{file}: keeps {caption}"
            );
        }
        assert!(
            button_with_caption(&mut h, "Add at End").is_none(),
            "{file}: keeps its normal Add caption"
        );
        assert!(
            button_with_caption(&mut h, "Clear").is_none(),
            "{file}: no Clear button on an unindexed table"
        );
    }
}

#[test]
fn r2_content_fixed_lines_paste_and_delete_do_not_shift() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-content-fixed-clipboard") else {
        eprintln!(
            "skipping r2_content_fixed_lines_paste_and_delete_do_not_shift: test data is missing"
        );
        return;
    };
    let doc = DocKey::Text("strings/dat004.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.grid)
        .expect("song names grid");
    let original = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    let total = original.len();
    assert!(total > 4);

    h.focus_widget(grid);
    h.ui()[grid].select(Some((2, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 2,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Delete));
    let _ = h.render();
    let after_delete = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    assert_eq!(
        after_delete.len(),
        total,
        "Delete clears the row without removing it"
    );
    assert_eq!(after_delete[2], "", "the selected line is cleared");
    assert_eq!(&after_delete[..2], &original[..2]);
    assert_eq!(&after_delete[3..], &original[3..]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat004.toml").lines,
        original
    );

    h.ui()[grid].select(Some((3, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 3,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("one\ntwo");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let after_paste = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    assert_eq!(after_paste.len(), total, "Paste does not shift lines");
    assert_eq!(after_paste[3], "one");
    assert_eq!(after_paste[4], "two");
    assert_eq!(&after_paste[..3], &original[..3]);
    assert_eq!(&after_paste[5..], &original[5..]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat004.toml").lines,
        original
    );

    // The Delete and Ctrl+V keys follow the same in-place rules.
    h.ui()[grid].select(Some((1, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 1,
    }));
    let _ = h.render();
    h.press_key(InputKey::Delete, Modifiers::NONE);
    let _ = h.render();
    let after_key_delete = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    assert_eq!(
        after_key_delete.len(),
        total,
        "Delete key keeps the line count"
    );
    assert_eq!(after_key_delete[1], "");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.ui()[grid].select(Some((1, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 1,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("key paste");
    h.press_key(InputKey::Char('v'), command_modifiers());
    let _ = h.render();
    let after_key_paste = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    assert_eq!(
        after_key_paste.len(),
        total,
        "Paste key keeps the line count"
    );
    assert_eq!(after_key_paste[1], "key paste");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    h.ui()[grid].select(Some((total - 1, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: total - 1,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("overflow one\noverflow two");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat004.toml").lines,
        original,
        "a paste that would add lines is refused"
    );
    let status_handle = h.app().status;
    let status = h.ui()[status_handle].text(0).unwrap_or("").to_owned();
    assert!(
        status.to_lowercase().contains("add at end") || status.to_lowercase().contains("shift"),
        "the status explains the refusal: {status:?}"
    );
}

#[test]
fn r2_content_add_while_filtered_selects_and_edits_new_row() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-content-add-filtered") else {
        eprintln!(
            "skipping r2_content_add_while_filtered_selects_and_edits_new_row: test data is missing"
        );
        return;
    };
    let doc = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let old_count = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.row_count())
        .expect("dialog doc");
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: "Server".to_owned(),
    }));
    let _ = h.render();
    let (grid, search) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| (strings.grid, strings.search))
        .expect("dialog controls");
    assert_eq!(h.ui()[search].text(), "Server");
    h.send(Msg::Strings(StringsMsg::AddLine { doc: doc.clone() }));
    let _ = h.render();
    let (row_count, selected, filter, visible, focus) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .expect("dialog state");
        (
            strings.row_count(),
            strings.selected,
            strings.filter.clone(),
            strings.visible.clone(),
            h.has_focus(grid),
        )
    };
    assert_eq!(row_count, old_count + 1);
    assert_eq!(
        selected,
        Some(old_count),
        "the new row is selected, not the first filtered row"
    );
    assert_eq!(
        filter, "",
        "the filter is cleared because it hid the new row"
    );
    assert_eq!(h.ui()[search].text(), "");
    assert!(visible.contains(&old_count), "the new row is visible");
    assert!(focus, "the grid receives focus for editing the new row");
    let status_handle = h.app().status;
    let status = h.ui()[status_handle].text(0).unwrap_or("").to_owned();
    let lower = status.to_lowercase();
    assert!(
        lower.contains("filter") && lower.contains("clear"),
        "status says the filter was cleared: {status:?}"
    );
    h.type_text("New dialog title");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let lines = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert_eq!(
        lines[old_count * 2],
        "New dialog title",
        "typing edits the new row rather than another row"
    );
}

#[test]
fn r2_content_cleared_rows_export_and_round_trip() {
    let Some((mut h, temp, _hooks, _project)) = load_fixture("r2-content-clear-export") else {
        eprintln!("skipping r2_content_cleared_rows_export_and_round_trip: test data is missing");
        return;
    };
    let edit = |h: &mut Harness<App>, file: &str, row: usize| {
        let doc = DocKey::Text(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        h.send(Msg::Strings(StringsMsg::SelectLine {
            doc: doc.clone(),
            row,
        }));
        h.send(Msg::Strings(StringsMsg::Clear { doc }));
        let _ = h.render();
    };
    edit(&mut h, "strings/dat004.toml", 2);
    edit(&mut h, "strings/dat005.toml", 0);
    edit(&mut h, "strings/dat006.toml", 0);
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let exported = export_client_map(&temp);

    let mut checked = Vec::new();
    for (stem, cleared) in [
        ("dat004", vec![2usize]),
        ("dat005", vec![0, 1]),
        ("dat007", vec![0, 1]),
        ("dat009", vec![0, 1]),
        ("dat011", vec![0, 1]),
        ("dat006", vec![0]),
        ("dat008", vec![0]),
        ("dat010", vec![0]),
        ("dat012", vec![0]),
    ] {
        let name = format!("{stem}.edf");
        let source = eostudio_formats::edf::decode_file(&name, &client_source(&name))
            .expect("decode source EDF");
        let exported_bytes = exported
            .get(&format!("data/{name}"))
            .unwrap_or_else(|| panic!("exported {name}"));
        let decoded =
            eostudio_formats::edf::decode_file(&name, exported_bytes).expect("decode exported EDF");
        assert_eq!(
            decoded.lines.len(),
            source.lines.len(),
            "{name}: the cleared rows stay in the file"
        );
        for &line in &cleared {
            assert_eq!(
                decoded.lines[line],
                "",
                "{name}: line {} is empty",
                line + 1
            );
        }
        for index in 0..source.lines.len() {
            if !cleared.contains(&index) {
                assert_eq!(
                    decoded.lines[index],
                    source.lines[index],
                    "{name}: line {}",
                    index + 1
                );
            }
        }
        let reencoded = eostudio_formats::edf::encode_file(&decoded).expect("re-encode EDF");
        assert_eq!(
            &reencoded, exported_bytes,
            "{name}: exported empty lines round-trip byte for byte"
        );
        checked.push((stem, decoded));
    }

    // Importing the exported client folder back into a fresh project keeps the empty lines.
    let mut fresh = Project::from_preset("0.0.28", "R2 Clear Reimport").expect("preset");
    let files: Vec<ClientFile> = exported
        .iter()
        .map(|(path, bytes)| ClientFile {
            path: path.clone(),
            bytes: bytes.clone(),
        })
        .collect();
    client::import(&files, &mut fresh).expect("reimport exported client");
    for (stem, decoded) in checked {
        let project_file = format!("strings/{stem}.toml");
        let bytes = fresh
            .client_files
            .get(&project_file)
            .unwrap_or_else(|| panic!("reimported {project_file}"));
        let reimported = edf_project_from_toml(&project_file, bytes).expect("parse reimported");
        assert_eq!(
            reimported.lines, decoded.lines,
            "{stem}: reimport keeps empty lines and line count"
        );
    }
}

#[test]
fn r2_content_strings_row_menu_matches_indexed_rules() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-content-row-menu") else {
        eprintln!(
            "skipping r2_content_strings_row_menu_matches_indexed_rules: test data is missing"
        );
        return;
    };
    let captions = |h: &mut Harness<App>| -> Vec<String> {
        h.menu_items()
            .into_iter()
            .map(|(caption, _)| caption.replace('&', ""))
            .collect()
    };
    let choose = |h: &mut Harness<App>, needle: &str| {
        let items = h.menu_items();
        let index = items
            .iter()
            .position(|(caption, enabled)| *enabled && caption.replace('&', "").contains(needle))
            .unwrap_or_else(|| panic!("menu item {needle} in {items:?}"));
        for _ in 0..=index {
            h.press_key(InputKey::Down, Modifiers::NONE);
        }
        h.press_key(InputKey::Enter, Modifiers::NONE);
        let _ = h.render();
    };

    let fixed = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(fixed.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::RowContext {
        doc: fixed.clone(),
        row: 0,
        col: 1,
        point: Point::new(40, 40),
    }));
    let _ = h.render();
    let items = captions(&mut h);
    assert_eq!(items, vec!["Add at End", "Clear"], "fixed row menu");
    choose(&mut h, "Clear");
    let cleared = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert_eq!(&cleared[..2], &["".to_owned(), "".to_owned()]);
    assert_eq!(cleared.len(), 276);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    let plain = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(plain.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::RowContext {
        doc: plain.clone(),
        row: 0,
        col: 1,
        point: Point::new(40, 40),
    }));
    let _ = h.render();
    let items = captions(&mut h);
    for expected in ["Insert Above", "Remove", "Move Up", "Move Down"] {
        assert!(
            items.iter().any(|caption| caption == expected),
            "unindexed row menu keeps {expected}: {items:?}"
        );
    }
    assert!(
        !items
            .iter()
            .any(|caption| caption == "Clear" || caption == "Add at End"),
        "unindexed row menu has no fixed-row actions: {items:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn r2_content_text_and_sheet_editor_screenshots() {
    for (width, height, suffix) in [(1024, 768, "1024"), (1920, 1080, "1920")] {
        let label = format!("r2-content-shots-{suffix}");
        let Some((mut h, _temp, _hooks, _project)) = load_fixture_at(&label, width, height) else {
            eprintln!(
                "skipping r2_content_text_and_sheet_editor_screenshots: test data is missing"
            );
            return;
        };
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();
        for (doc, name) in [
            (
                DocKey::Text("strings/dat005.toml".to_owned()),
                "dialog-texts",
            ),
            (DocKey::Text("strings/dat006.toml".to_owned()), "ui-texts"),
            (
                DocKey::GfxSheet {
                    file: "gfx021".to_owned(),
                    id: 1,
                },
                "sheet-editor",
            ),
        ] {
            h.send(Msg::Document(DocumentMsg::Open(doc)));
            let _ = h.render();
            let _ = h.render();
            save_app_screenshot(&mut h, &format!("r2-content-{name}-{suffix}.png"));
        }
    }
}

fn r2_strings_doc<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::strings_doc::StringsDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .expect("strings document")
}

fn r2_undo_cursor(h: &Harness<App>, doc: &DocKey) -> usize {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .map(|document| document.undo.cursor())
        .unwrap_or(0)
}

fn r2_choose_menu(h: &mut Harness<App>, needle: &str) {
    let items = h.menu_items();
    let index = items
        .iter()
        .position(|(caption, enabled)| *enabled && caption.replace('&', "").contains(needle))
        .unwrap_or_else(|| panic!("menu item {needle} in {items:?}"));
    for _ in 0..=index {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn r2_group_paste_is_a_block_in_place_and_refuses_overflow() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-fix-group-paste") else {
        eprintln!(
            "skipping r2_group_paste_is_a_block_in_place_and_refuses_overflow: test data is missing"
        );
        return;
    };
    let files = [
        "strings/dat005.toml",
        "strings/dat007.toml",
        "strings/dat009.toml",
        "strings/dat011.toml",
    ];
    let baseline: Vec<Vec<String>> = files
        .iter()
        .map(|file| project_edf(&current_project(&h), file).lines)
        .collect();
    let doc = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: doc.clone(),
        checked: true,
    }));
    let _ = h.render();
    let grid = r2_strings_doc(&h, &doc).grid;

    // Copy dialog 1 (a full grid row) and paste it on dialog 5: every language
    // column is overwritten in place, one undo step, no row count change.
    h.focus_widget(grid);
    h.ui()[grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    assert!(h.clipboard().contains('\t'), "a copied row is tabbed");
    h.focus_widget(grid);
    h.ui()[grid].select(Some((4, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 4,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    for (file, before) in files.iter().zip(&baseline) {
        let after = project_edf(&current_project(&h), file).lines;
        assert_eq!(after.len(), before.len(), "{file}: paste adds no rows");
        assert_eq!(
            &after[8..10],
            &before[..2],
            "{file}: dialog 5 gets dialog 1"
        );
        for index in (0..before.len()).filter(|index| *index < 8 || *index > 9) {
            assert_eq!(after[index], before[index], "{file}: line {}", index + 1);
        }
        assert!(
            after.iter().all(|line| !line.contains(['\t', '\n', '\r'])),
            "{file}: no tab or line break enters a line"
        );
    }
    assert_eq!(
        r2_undo_cursor(&h, &doc),
        1,
        "one undo step for a block paste"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    for (file, before) in files.iter().zip(&baseline) {
        assert_eq!(&project_edf(&current_project(&h), file).lines, before);
    }

    // Plain text from another program splits on tabs and line breaks from the
    // selected cell, and still changes the files in one undo step.
    h.focus_widget(grid);
    h.ui()[grid].select(Some((2, 3)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 2,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("Alpha\tBeta\nGamma\tDelta");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let dutch = project_edf(&current_project(&h), "strings/dat007.toml").lines;
    assert_eq!(&dutch[4..8], &["Alpha", "Beta", "Gamma", "Delta"]);
    assert_eq!(dutch.len(), baseline[1].len());
    assert!(dutch.iter().all(|line| !line.contains(['\t', '\n', '\r'])));
    assert_eq!(r2_undo_cursor(&h, &doc), 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat007.toml").lines,
        baseline[1]
    );

    // A block that runs past the last row or last column changes nothing.
    let before = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .project
        .client_files
        .clone();
    h.focus_widget(grid);
    h.ui()[grid].select(Some((137, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 137,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("X\nY");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    assert_eq!(
        &h.app().open.as_ref().expect("open").project.client_files,
        &before,
        "vertical overflow changes nothing"
    );
    let status_handle = h.app().status;
    let status = h.ui()[status_handle]
        .text(0)
        .unwrap_or("")
        .to_owned()
        .to_lowercase();
    assert!(
        status.contains("fit") && status.contains("changed"),
        "status explains the refused block: {status:?}"
    );
    h.focus_widget(grid);
    h.ui()[grid].select(Some((2, 2)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 2,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("A\tB\tC\tD\tE\tF\tG\tH\tI");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    assert_eq!(
        &h.app().open.as_ref().expect("open").project.client_files,
        &before,
        "horizontal overflow changes nothing"
    );

    // A line break in the detail pane is refused and never shifts later rows.
    h.focus_widget(grid);
    h.ui()[grid].select(Some((0, 2)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::DetailChanged {
        doc: doc.clone(),
        text: "Line one\nLine two".to_owned(),
    }));
    let _ = h.render();
    let detail_error = r2_strings_doc(&h, &doc).detail_error;
    let error = h.ui()[detail_error].caption().to_owned();
    assert!(
        error.contains("line breaks"),
        "detail pane refuses line breaks: {error:?}"
    );
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat005.toml").lines,
        baseline[0],
        "the rejected detail edit leaves every dialog line in place"
    );
    assert_eq!(r2_undo_cursor(&h, &doc), 0);
}

#[test]
fn r2_keep_filter_when_clearing_removing_or_moving_filtered_rows() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-fix-keep-filter") else {
        eprintln!(
            "skipping r2_keep_filter_when_clearing_removing_or_moving_filtered_rows: test data is missing"
        );
        return;
    };
    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: dialog.clone(),
        text: "Server".to_owned(),
    }));
    let _ = h.render();
    let (grid, search, first_visible, before_visible) = {
        let strings = r2_strings_doc(&h, &dialog);
        (
            strings.grid,
            strings.search,
            strings.visible[0],
            strings.visible.len(),
        )
    };
    assert!(before_visible >= 1);
    h.focus_widget(grid);
    h.ui()[grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::Clear {
        doc: dialog.clone(),
    }));
    let _ = h.render();
    let (filter, visible, selected) = {
        let strings = r2_strings_doc(&h, &dialog);
        (
            strings.filter.clone(),
            strings.visible.clone(),
            strings.selected,
        )
    };
    assert_eq!(filter, "Server", "Clear keeps the active filter");
    assert_eq!(h.ui()[search].text(), "Server");
    assert!(
        !visible.contains(&first_visible),
        "the cleared row leaves the filter"
    );
    let expected_next = visible
        .iter()
        .copied()
        .find(|index| *index >= first_visible)
        .or_else(|| visible.last().copied());
    assert_eq!(
        selected, expected_next,
        "selection moves to the nearest visible row"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Add at End while filtered still clears the filter to reveal the new row.
    h.send(Msg::Strings(StringsMsg::AddLine {
        doc: dialog.clone(),
    }));
    let _ = h.render();
    assert_eq!(r2_strings_doc(&h, &dialog).filter, "");
    let status_handle = h.app().status;
    let status = h.ui()[status_handle]
        .text(0)
        .unwrap_or("")
        .to_owned()
        .to_lowercase();
    assert!(
        status.contains("filter") && status.contains("clear"),
        "{status:?}"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Remove keeps the filter on a non-indexed list document.
    let credits = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(credits.clone())));
    let _ = h.render();
    let credit_lines = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    let unique = credit_lines
        .iter()
        .enumerate()
        .find_map(|(index, line)| {
            let lower = line.to_lowercase();
            (!lower.is_empty()
                && credit_lines
                    .iter()
                    .enumerate()
                    .all(|(other, text)| other == index || !text.to_lowercase().contains(&lower)))
            .then_some((index, line.clone()))
        })
        .expect("a unique credit line");
    let filter_text = unique.1.clone();
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: credits.clone(),
        text: filter_text.clone(),
    }));
    let _ = h.render();
    let credit_grid = r2_strings_doc(&h, &credits).grid;
    h.focus_widget(credit_grid);
    h.ui()[credit_grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: credits.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::RemoveLine {
        doc: credits.clone(),
    }));
    let _ = h.render();
    assert_eq!(
        r2_strings_doc(&h, &credits).filter,
        filter_text,
        "Remove keeps the filter"
    );
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat001.toml")
            .lines
            .len(),
        credit_lines.len() - 1
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Move keeps the filter when the moved row's new position is filtered out.
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: credits.clone(),
        text: "28".to_owned(),
    }));
    let _ = h.render();
    let visible = r2_strings_doc(&h, &credits).visible.clone();
    let moved_row = visible
        .iter()
        .position(|index| *index == 27)
        .expect("the 28th line matches the line-number filter");
    h.focus_widget(credit_grid);
    h.ui()[credit_grid].select(Some((moved_row, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: credits.clone(),
        row: moved_row,
    }));
    h.send(Msg::Strings(StringsMsg::MoveLine {
        doc: credits.clone(),
        delta: -1,
    }));
    let _ = h.render();
    assert_eq!(
        r2_strings_doc(&h, &credits).filter,
        "28",
        "Move keeps the filter"
    );
    let moved = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    assert_eq!(moved[26], credit_lines[27]);
    assert_eq!(moved[27], credit_lines[26]);
    assert!(r2_strings_doc(&h, &credits).selected.is_some());
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
}

#[test]
fn r2_clear_remove_and_row_menu_follow_multi_row_selection() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-fix-multi-select") else {
        eprintln!(
            "skipping r2_clear_remove_and_row_menu_follow_multi_row_selection: test data is missing"
        );
        return;
    };
    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    let grid = r2_strings_doc(&h, &dialog).grid;
    let select_rows = |h: &mut Harness<App>, from: usize, to: usize| {
        let grid = r2_strings_doc(h, &dialog).grid;
        h.focus_widget(grid);
        h.ui()[grid].select(Some((from, 1)));
        for _ in from..to {
            h.press_key(InputKey::Down, Modifiers::SHIFT);
        }
        let _ = h.render();
    };
    select_rows(&mut h, 0, 2);
    assert_eq!(
        h.ui()[grid].selection(),
        Some(((0, 1), (2, 1))),
        "three rows selected"
    );
    let clear = button_with_caption(&mut h, "Clear").expect("Clear button");
    h.click_widget(clear);
    let _ = h.render();
    for file in [
        "strings/dat005.toml",
        "strings/dat007.toml",
        "strings/dat009.toml",
        "strings/dat011.toml",
    ] {
        let lines = project_edf(&current_project(&h), file).lines;
        assert_eq!(lines.len(), 276, "{file}: rows stay");
        assert!(
            lines[..6].iter().all(String::is_empty),
            "{file}: rows 1-3 cleared"
        );
        assert!(
            !lines[6].is_empty() && !lines[7].is_empty(),
            "{file}: row 4 kept"
        );
    }
    assert_eq!(
        r2_undo_cursor(&h, &dialog),
        1,
        "clearing a selection is one undo"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Right-clicking inside the selection keeps it; the row menu clears all selected rows.
    select_rows(&mut h, 0, 1);
    h.send(Msg::Strings(StringsMsg::RowContext {
        doc: dialog.clone(),
        row: 1,
        col: 1,
        point: Point::new(40, 40),
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].selection(),
        Some(((0, 1), (1, 1))),
        "right-click inside a selection keeps it"
    );
    r2_choose_menu(&mut h, "Clear");
    let lines = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert!(
        lines[..4].iter().all(String::is_empty),
        "row menu clears both selected dialogs"
    );
    assert!(!lines[4].is_empty(), "row 3 kept");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Right-clicking outside selects that row instead.
    select_rows(&mut h, 0, 1);
    h.send(Msg::Strings(StringsMsg::RowContext {
        doc: dialog.clone(),
        row: 4,
        col: 1,
        point: Point::new(40, 40),
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].selection(),
        Some(((4, 1), (4, 1))),
        "right-click outside collapses selection to the clicked row"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Remove does the same in a document that keeps Remove.
    let credits = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(credits.clone())));
    let _ = h.render();
    let credit_grid = r2_strings_doc(&h, &credits).grid;
    let credit_lines = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    h.focus_widget(credit_grid);
    h.ui()[credit_grid].select(Some((1, 1)));
    h.press_key(InputKey::Down, Modifiers::SHIFT);
    h.press_key(InputKey::Down, Modifiers::SHIFT);
    let _ = h.render();
    assert_eq!(h.ui()[credit_grid].selection(), Some(((1, 1), (3, 1))));
    let remove = button_with_caption(&mut h, "Remove").expect("Remove button");
    h.click_widget(remove);
    let _ = h.render();
    let after = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    assert_eq!(
        after.len(),
        credit_lines.len() - 3,
        "Remove button removes all selected rows"
    );
    assert_eq!(&after[..1], &credit_lines[..1]);
    assert_eq!(&after[1..], &credit_lines[4..]);
    assert_eq!(r2_undo_cursor(&h, &credits), 1);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Row menu Remove keeps a multi-row selection inside it and removes the whole selection.
    h.focus_widget(credit_grid);
    h.ui()[credit_grid].select(Some((1, 1)));
    h.press_key(InputKey::Down, Modifiers::SHIFT);
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::RowContext {
        doc: credits.clone(),
        row: 2,
        col: 1,
        point: Point::new(40, 40),
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[credit_grid].selection(),
        Some(((1, 1), (2, 1))),
        "right-click inside the Remove selection keeps it"
    );
    r2_choose_menu(&mut h, "Remove");
    let after = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    assert_eq!(after.len(), credit_lines.len() - 2);
    assert_eq!(&after[..1], &credit_lines[..1]);
    assert_eq!(&after[1..], &credit_lines[3..]);
}

#[test]
fn r2_group_and_song_paste_under_filter_use_visible_rows() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-fix2-filter-paste") else {
        eprintln!(
            "skipping r2_group_and_song_paste_under_filter_use_visible_rows: test data is missing"
        );
        return;
    };
    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    let dialog_files = [
        "strings/dat005.toml",
        "strings/dat007.toml",
        "strings/dat009.toml",
        "strings/dat011.toml",
    ];
    let dialog_baseline: Vec<Vec<String>> = dialog_files
        .iter()
        .map(|file| project_edf(&current_project(&h), file).lines)
        .collect();
    let mut found = None;
    for needle in [
        "Server",
        "Wrong",
        "Password",
        "Account",
        "Connection",
        "Login",
        "a",
        "e",
    ] {
        h.send(Msg::Strings(StringsMsg::Filter {
            doc: dialog.clone(),
            text: needle.to_owned(),
        }));
        let _ = h.render();
        let visible = r2_strings_doc(&h, &dialog).visible.clone();
        if visible.len() >= 2 && visible[1] > visible[0] + 1 {
            found = Some((needle.to_owned(), visible));
            break;
        }
    }
    let (needle, visible) = found.expect("a filter matching non-adjacent dialogs");
    let (first, second) = (visible[0], visible[1]);
    let hidden = first + 1;
    assert!(
        hidden < second,
        "there is a hidden row between the visible targets"
    );
    let grid = r2_strings_doc(&h, &dialog).grid;
    h.focus_widget(grid);
    h.ui()[grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("FOne\tFTwo\nGOne\tGTwo");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let english = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert_eq!(
        (&english[first * 2], &english[first * 2 + 1]),
        (&"FOne".to_owned(), &"FTwo".to_owned()),
        "first visible row receives the first pasted row"
    );
    assert_eq!(
        (&english[second * 2], &english[second * 2 + 1]),
        (&"GOne".to_owned(), &"GTwo".to_owned()),
        "second visible row receives the second pasted row"
    );
    assert_eq!(
        &english[hidden * 2..hidden * 2 + 2],
        &dialog_baseline[0][hidden * 2..hidden * 2 + 2],
        "the hidden row between them is not overwritten"
    );
    for (file, baseline) in dialog_files.iter().zip(&dialog_baseline).skip(1) {
        assert_eq!(
            &project_edf(&current_project(&h), file).lines,
            baseline,
            "{file}: other languages are untouched"
        );
    }
    assert_eq!(
        r2_strings_doc(&h, &dialog).filter,
        needle,
        "filter stays on"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat005.toml").lines,
        dialog_baseline[0]
    );

    // More pasted rows than visible rows below refuses the whole block.
    let before = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .project
        .client_files
        .clone();
    let last_visual = visible.len() - 1;
    h.focus_widget(grid);
    h.ui()[grid].select(Some((last_visual, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: last_visual,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("OverOne\nOverTwo");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    assert_eq!(
        &h.app().open.as_ref().expect("open").project.client_files,
        &before,
        "overflow against visible rows changes nothing"
    );
    let status_handle = h.app().status;
    let status = h.ui()[status_handle]
        .text(0)
        .unwrap_or("")
        .to_owned()
        .to_lowercase();
    assert!(
        status.contains("fit") && status.contains("changed"),
        "{status:?}"
    );

    // Song Names (fixed line table) does the same under a filter.
    let songs = DocKey::Text("strings/dat004.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(songs.clone())));
    let _ = h.render();
    let song_baseline = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    let mut song_match = None;
    for needle in ["e", "a", "i", "o", "n", "s", "t", "r"] {
        h.send(Msg::Strings(StringsMsg::Filter {
            doc: songs.clone(),
            text: needle.to_owned(),
        }));
        let _ = h.render();
        let visible = r2_strings_doc(&h, &songs).visible.clone();
        if visible.len() >= 2 && visible[1] > visible[0] + 1 {
            song_match = Some((needle.to_owned(), visible));
            break;
        }
    }
    let (song_needle, song_visible) =
        song_match.expect("a filter matching non-adjacent song names");
    let (sfirst, ssecond) = (song_visible[0], song_visible[1]);
    let song_grid = r2_strings_doc(&h, &songs).grid;
    h.focus_widget(song_grid);
    h.ui()[song_grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: songs.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("SongOne\nSongTwo");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let after = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    assert_eq!(after.len(), song_baseline.len());
    assert_eq!(after[sfirst], "SongOne");
    assert_eq!(after[ssecond], "SongTwo");
    assert_eq!(
        after[sfirst + 1],
        song_baseline[sfirst + 1],
        "the hidden song name between them is untouched"
    );
    assert_eq!(r2_strings_doc(&h, &songs).filter, song_needle);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat004.toml").lines,
        song_baseline
    );
}

#[test]
fn r2_paste_ignores_one_trailing_line_break_from_other_programs() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r2-fix2-trailing-break") else {
        eprintln!(
            "skipping r2_paste_ignores_one_trailing_line_break_from_other_programs: test data is missing"
        );
        return;
    };
    let dialog = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(dialog.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: dialog.clone(),
        checked: true,
    }));
    let _ = h.render();
    let english_baseline = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    let grid = r2_strings_doc(&h, &dialog).grid;
    let paste_at = |h: &mut Harness<App>, row: usize, col: usize, text: &str| {
        let grid = r2_strings_doc(h, &dialog).grid;
        h.focus_widget(grid);
        h.ui()[grid].select(Some((row, col)));
        h.send(Msg::Strings(StringsMsg::SelectLine {
            doc: dialog.clone(),
            row,
        }));
        let _ = h.render();
        h.ui().set_clipboard_text(text);
        h.send(Msg::Menu(MenuMsg::Paste));
        let _ = h.render();
    };
    paste_at(&mut h, 2, 1, "TitleOne\tMsgOne\n");
    let english = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert_eq!(&english[4..6], &["TitleOne", "MsgOne"]);
    assert_eq!(
        &english[6..8],
        &english_baseline[6..8],
        "one trailing LF does not blank the next dialog row"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    paste_at(&mut h, 2, 1, "CrlfTitle\tCrlfMsg\r\n");
    let english = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert_eq!(&english[4..6], &["CrlfTitle", "CrlfMsg"]);
    assert_eq!(
        &english[6..8],
        &english_baseline[6..8],
        "one trailing CRLF does not blank the next dialog row"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat005.toml").lines,
        english_baseline
    );

    // Empty lines in the middle still paste as empty rows.
    paste_at(&mut h, 2, 1, "KeepOne\tKeepA\n\nKeepThree\tKeepC\n");
    let english = project_edf(&current_project(&h), "strings/dat005.toml").lines;
    assert_eq!(&english[4..6], &["KeepOne", "KeepA"]);
    assert_eq!(&english[6..8], &["", ""]);
    assert_eq!(&english[8..10], &["KeepThree", "KeepC"]);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Song Names overwrite paste ignores one trailing line break too.
    let songs = DocKey::Text("strings/dat004.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(songs.clone())));
    let _ = h.render();
    let song_baseline = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    let song_grid = r2_strings_doc(&h, &songs).grid;
    h.focus_widget(song_grid);
    h.ui()[song_grid].select(Some((2, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: songs.clone(),
        row: 2,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("TrailingSong\n");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let songs_after = project_edf(&current_project(&h), "strings/dat004.toml").lines;
    assert_eq!(songs_after[2], "TrailingSong");
    assert_eq!(
        songs_after[3], song_baseline[3],
        "one trailing LF does not blank the next song name"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Insert-type paste on Credits adds exactly one line.
    let credits = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(credits.clone())));
    let _ = h.render();
    let credit_baseline = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    let credit_grid = r2_strings_doc(&h, &credits).grid;
    h.focus_widget(credit_grid);
    h.ui()[credit_grid].select(Some((1, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: credits.clone(),
        row: 1,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("OneCredit\n");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let credits_after = project_edf(&current_project(&h), "strings/dat001.toml").lines;
    let mut expected_credits = credit_baseline.clone();
    expected_credits.insert(2, "OneCredit".to_owned());
    assert_eq!(credits_after, expected_credits);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Insert-type paste on the Word Filter adds exactly one word.
    let filter = DocKey::Text("strings/dat003.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(filter.clone())));
    let _ = h.render();
    let word_list = |h: &Harness<App>| -> Vec<String> {
        let edf = project_edf(&current_project(h), "strings/dat003.toml");
        let line = edf.lines.first().cloned().unwrap_or_default();
        let mut words: Vec<String> = line.split(':').map(str::to_owned).collect();
        if line.ends_with(':') {
            words.pop();
        }
        words
    };
    let words_before = word_list(&h);
    let filter_grid = r2_strings_doc(&h, &filter).grid;
    h.focus_widget(filter_grid);
    h.ui()[filter_grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: filter.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.ui().set_clipboard_text("onewordonly\n");
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let mut expected_words = words_before;
    expected_words.insert(1, "onewordonly".to_owned());
    assert_eq!(word_list(&h), expected_words);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Rows copied inside EO Studio keep an empty last row exactly as copied.
    let dialog_grid = r2_strings_doc(&h, &dialog).grid;
    h.send(Msg::Document(DocumentMsg::Activate(dialog.clone())));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::EditCell {
        doc: dialog.clone(),
        row: 2,
        col: 8,
        text: String::new(),
    }));
    let _ = h.render();
    h.focus_widget(dialog_grid);
    h.ui()[dialog_grid].select(Some((2, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: 2,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    h.ui()[dialog_grid].select(Some((5, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: dialog.clone(),
        row: 5,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    let portuguese = project_edf(&current_project(&h), "strings/dat011.toml").lines;
    assert_eq!(
        portuguese[5 * 2 + 1],
        "",
        "an empty last cell copied inside EO Studio stays empty"
    );
    let _ = grid;
}

// ---------------------------------------------------------------------------
// r4-texts: translator view, untranslated filter, Ctrl+Enter and warnings.
// ---------------------------------------------------------------------------

#[test]
fn r4_translations_side_by_side_filter_progress_shortcuts_and_warnings() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture_with("r4-translations", |project| {
        let english = "strings/dat005.toml";
        let bytes = project
            .client_files
            .get(english)
            .cloned()
            .expect("English dialog file");
        let mut edf = edf_project_from_toml(english, &bytes).expect("parse English");
        edf.lines[0] = "Hello %s [name]".to_owned();
        let updated = edf_project_to_toml(&edf).expect("serialize English");
        project.insert_client_file(english.to_owned(), updated);

        let dutch = "strings/dat007.toml";
        let bytes = project
            .client_files
            .get(dutch)
            .cloned()
            .expect("Dutch dialog file");
        let mut edf = edf_project_from_toml(dutch, &bytes).expect("parse Dutch");
        edf.lines[0] = "Hallo".to_owned();
        edf.lines[1].clear();
        edf.lines.pop();
        let updated = edf_project_to_toml(&edf).expect("serialize Dutch");
        project.insert_client_file(dutch.to_owned(), updated);
    }) else {
        eprintln!("skipping r4_translations: test data is missing");
        return;
    };
    let doc = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (
        grid,
        source_combo,
        target_combo,
        source_title_editor,
        source_editor,
        target_title_editor,
        detail_editor,
        detail_warning,
        untranslated_check,
        progress_label,
    ) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .expect("strings document");
        (
            strings.grid,
            strings.source_combo,
            strings.target_combo,
            strings.source_title_editor,
            strings.source_editor,
            strings.target_title_editor,
            strings.detail_editor,
            strings.detail_warning,
            strings.untranslated_check,
            strings.progress_label,
        )
    };
    assert!(h.ui()[source_combo].is_visible());
    assert!(h.ui()[target_combo].is_visible());
    assert_eq!(h.ui()[source_combo].len(), 4);
    assert_eq!(h.ui()[target_combo].len(), 4);
    let source_rect = h.widget_rect(source_editor).expect("source editor visible");
    let target_rect = h
        .widget_rect(detail_editor)
        .expect("translation editor visible");
    assert!(
        source_rect.right() <= target_rect.x,
        "source and translation sit side by side: {source_rect:?} / {target_rect:?}"
    );

    h.ui()[grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[source_title_editor].text(), "Hello %s [name]");
    assert_eq!(
        h.ui()[source_editor].text(),
        "The server could not process the login. Please try again in a few seconds."
    );
    assert_eq!(h.ui()[target_title_editor].text(), "Hallo");
    assert_eq!(h.ui()[detail_editor].text(), "");
    let warning = h.ui()[detail_warning].caption().to_owned();
    assert!(
        h.ui()[detail_warning].is_visible() && warning.contains("%s") && !warning.contains('['),
        "missing placeholders warn, ordinary brackets do not: {warning}"
    );
    assert_eq!(
        h.ui()[progress_label].caption(),
        "136 of 138 translated",
        "progress counts translated rows for the chosen language"
    );
    assert_eq!(
        h.ui()[untranslated_check].caption(),
        "Untranslated (2)",
        "the filter shows its count"
    );

    // The Untranslated filter narrows the grid to rows still missing a translation.
    h.send(Msg::Strings(StringsMsg::UntranslatedFilter {
        doc: doc.clone(),
        checked: true,
    }));
    let _ = h.render();
    let visible = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .map(|strings| strings.visible.clone())
        .expect("strings visible rows");
    assert_eq!(visible, vec![0, 137]);
    assert_eq!(h.ui()[grid].rows(), 2);
    h.send(Msg::Strings(StringsMsg::UntranslatedFilter {
        doc: doc.clone(),
        checked: false,
    }));
    let _ = h.render();

    // Ctrl+Enter saves the translation and moves to the next missing one.
    h.ui()[grid].select(Some((0, 4)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[detail_editor].text(), "");
    h.focus_widget(detail_editor);
    h.type_text("Probeer later");
    let _ = h.render();
    h.press_key(InputKey::Enter, command_modifiers());
    let _ = h.render();
    let dutch = project_edf(&current_project(&h), "strings/dat007.toml");
    assert_eq!(
        dutch.lines.get(1).map(String::as_str),
        Some("Probeer later"),
        "Ctrl+Enter saves the edited translation"
    );
    let strings = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.strings.as_ref())
        .expect("strings document");
    assert_eq!(strings.selected, Some(137), "moves to the next missing row");
    assert_eq!(h.ui()[detail_editor].text(), "");

    // Each side has its own language chooser.
    h.ui()[grid].select(Some((0, 1)));
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::TargetLanguage {
        doc: doc.clone(),
        row: 3,
    }));
    let _ = h.render();
    let portuguese = project_edf(&current_project(&h), "strings/dat011.toml");
    assert_eq!(h.ui()[target_combo].selection(), Some(3));
    assert_eq!(h.ui()[target_title_editor].text(), portuguese.lines[0]);
    assert_eq!(h.ui()[detail_editor].text(), portuguese.lines[1]);
    h.send(Msg::Strings(StringsMsg::SourceLanguage {
        doc: doc.clone(),
        row: 1,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[source_combo].selection(), Some(1));
    assert_eq!(h.ui()[source_title_editor].text(), "Hallo");
    assert_eq!(h.ui()[source_editor].text(), "Probeer later");

    // The fixed-position dialog table keeps only Add at End and Clear.
    assert!(button_with_caption(&mut h, "Add at End").is_some());
    assert!(button_with_caption(&mut h, "Clear").is_some());
    for caption in ["Insert Above", "Remove", "Move Up", "Move Down"] {
        assert!(
            button_with_caption(&mut h, caption).is_none(),
            "{caption} is hidden on a fixed-position table"
        );
    }

    // Placeholder and client-special checks are also unit-testable.
    let warnings = crate::strings_doc::translation_warnings("Hi %s ~ [x]", "Hallo");
    let joined = warnings.join(" ");
    assert!(joined.contains("%s"), "{joined}");
    assert!(!joined.contains('~') && !joined.contains('['), "{joined}");
    assert!(crate::strings_doc::translation_warnings("Hi %s ~ [x]", "Hallo %s ~ [x]").is_empty());
    let link = crate::strings_doc::translation_warnings("*Click here", "Klik hier").join(" ");
    assert!(link.contains('*'), "{link}");
}

// ---------------------------------------------------------------------------
// r4-texts: help page buttons, tag completion, link picker, create page and
// preview following the caret.
// ---------------------------------------------------------------------------

#[test]
fn r4_help_buttons_completion_picker_create_page_and_preview_follow() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture("r4-help-editing") else {
        eprintln!("skipping r4_help_buttons: test data is missing");
        return;
    };
    let doc = DocKey::Text("help/buttons.txt".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (memo, link_button, title_button, bold_button, link_picker, scroll) = {
        let help = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.help.as_ref())
            .expect("help document");
        (
            help.memo,
            help.link_button,
            help.title_button,
            help.bold_button,
            help.link_picker,
            help.scroll,
        )
    };
    assert!(button_with_caption(&mut h, "Insert Link").is_some());
    assert!(button_with_caption(&mut h, "Title").is_some());
    assert!(button_with_caption(&mut h, "Bold").is_some());

    // Typing no longer writes an Output line per key.
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: "Hello world\n".to_owned(),
    }));
    let _ = h.render();
    let output_before = h.app().output_lines.len();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(11);
    h.type_text("x");
    let _ = h.render();
    assert_eq!(
        h.app().output_lines.len(),
        output_before,
        "typing does not log an Output line per key"
    );
    assert!(
        !h.app()
            .output_lines
            .iter()
            .any(|line| line.starts_with("Edited help/"))
    );

    // Title and Bold turn the current line into the matching line tag.
    h.ui()[memo].set_caret(2);
    h.click_widget(title_button);
    let _ = h.render();
    let title_source = help_source(
        h.app().open.as_ref().unwrap().project.as_ref(),
        "help/buttons.txt",
    );
    assert!(
        title_source.starts_with("<title>Hello worldx"),
        "Title prefixes the line: {title_source:?}"
    );
    h.click_widget(bold_button);
    let _ = h.render();
    let bold_source = help_source(
        h.app().open.as_ref().unwrap().project.as_ref(),
        "help/buttons.txt",
    );
    assert!(
        bold_source.starts_with("<bold>Hello worldx"),
        "Bold replaces the line tag: {bold_source:?}"
    );

    // Tag completion offers the EHF tags.
    h.ui()[memo].set_text("<bo");
    h.focus_widget(memo);
    h.ui()[memo].set_caret(3);
    h.press_key(InputKey::Char(' '), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.ui()[memo].completion_open(), "tag completion opens");
    assert_eq!(
        h.ui()[memo].completion_selected(),
        Some("<bold>"),
        "typing the start of a tag filters to it"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(h.ui()[memo].text(), "<bold>");

    // Insert Link picks a page by its title.
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: "\n".to_owned(),
    }));
    let _ = h.render();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(0);
    h.click_widget(link_button);
    let _ = h.render();
    assert!(h.ui()[link_picker].is_open(), "page picker opens");
    let row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.help.as_ref())
        .and_then(|help| {
            help.link_pages
                .iter()
                .position(|(_, title)| title == "Buttons")
        })
        .expect("Buttons page in picker");
    h.send(Msg::HelpDoc(HelpDocMsg::LinkPicked {
        doc: doc.clone(),
        row,
    }));
    let _ = h.render();
    let linked = help_source(
        h.app().open.as_ref().unwrap().project.as_ref(),
        "help/buttons.txt",
    );
    assert!(
        linked.contains("<link buttons>Buttons"),
        "link inserts the chosen page title: {linked:?}"
    );

    // A broken link offers to create the missing page.
    let broken = append_help_line(&linked, "<link nowhere>Missing page");
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: broken,
    }));
    let _ = h.render();
    let link_row = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.help.as_ref())
        .and_then(|help| {
            help.preview
                .iter()
                .position(|line| line.link.as_deref() == Some("nowhere"))
        })
        .expect("broken link preview row");
    h.send(Msg::HelpDoc(HelpDocMsg::PreviewClick {
        doc: doc.clone(),
        x: 60,
        y: 4 + link_row as i32 * 14 + 2,
    }));
    let _ = h.render();
    let create = button_with_caption(&mut h, "Create This Page")
        .expect("broken link offers Create This Page");
    h.click_widget(create);
    let _ = h.render();
    let _ = h.render();
    assert!(
        current_project(&h)
            .client_files
            .contains_key("help/nowhere.txt"),
        "Create This Page adds the missing page"
    );

    // Undo in the help source removes one typed word at a time.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: "one\n".to_owned(),
    }));
    let _ = h.render();
    h.focus_widget(memo);
    h.ui()[memo].set_caret(3);
    h.type_text(" two");
    let _ = h.render();
    assert_eq!(
        help_source(
            h.app().open.as_ref().unwrap().project.as_ref(),
            "help/buttons.txt"
        ),
        "one two\n"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        help_source(
            h.app().open.as_ref().unwrap().project.as_ref(),
            "help/buttons.txt"
        ),
        "one \n",
        "undo removes the last word only"
    );

    // The preview follows the caret down a long page.
    let long_source: String = (0..90)
        .map(|index| format!("<normal noicon>Line {index}\n"))
        .collect();
    h.send(Msg::HelpDoc(HelpDocMsg::TextChanged {
        doc: doc.clone(),
        text: long_source,
    }));
    let _ = h.render();
    let end = h.ui()[memo].text().chars().count();
    h.ui()[memo].set_caret(end);
    h.send(Msg::HelpDoc(HelpDocMsg::CaretMoved {
        doc: doc.clone(),
        caret: end,
    }));
    let _ = h.render();
    assert!(
        h.ui()[scroll].position().y > 0,
        "preview scrolls to the caret line"
    );
}

// ---------------------------------------------------------------------------
// r4-texts review round 1: translator layout, title/message, languages,
// filtered editing, splitter and warnings.
// ---------------------------------------------------------------------------

#[test]
fn r4_translations_review_layout_title_message_languages_and_splitter() {
    let Some((mut h, _temp, _hooks, _project)) = load_fixture_at("r4-tr-review-layout", 1024, 768)
    else {
        eprintln!("skipping r4_translations_review_layout: test data is missing");
        return;
    };
    let doc = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let _ = h.render();
    let (
        grid,
        detail_group,
        detail_splitter,
        source_combo,
        target_combo,
        untranslated_check,
        all_languages_check,
        progress_label,
        source_title_editor,
        source_editor,
        target_title_editor,
        detail_editor,
    ) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .expect("strings doc");
        (
            strings.grid,
            strings.detail_group,
            strings.detail_splitter,
            strings.source_combo,
            strings.target_combo,
            strings.untranslated_check,
            strings.all_languages_check,
            strings.progress_label,
            strings.source_title_editor,
            strings.source_editor,
            strings.target_title_editor,
            strings.detail_editor,
        )
    };
    // No group caption over the controls; one line for choosers, filter and progress.
    assert_eq!(
        h.ui()[detail_group].caption(),
        "",
        "translator view leaves out the Selected Text caption"
    );
    let control_rects = [
        h.widget_rect(source_combo).expect("source combo visible"),
        h.widget_rect(target_combo).expect("target combo visible"),
        h.widget_rect(all_languages_check)
            .expect("all languages visible"),
        h.widget_rect(untranslated_check)
            .expect("untranslated visible"),
        h.widget_rect(progress_label).expect("progress visible"),
    ];
    let mut last_right: i32 = 0;
    let row_y = h.widget_rect(source_combo).expect("source combo visible").y;
    for rect in control_rects {
        assert!(
            (rect.y - row_y).abs() <= 6,
            "choosers, filter and progress are in one line: {rect:?}"
        );
        assert!(rect.x >= last_right.saturating_sub(1));
        last_right = rect.right();
    }
    let grid_rect = h.widget_rect(grid).expect("grid visible");
    let detail_rect = h.widget_rect(detail_group).expect("detail visible");
    let splitter_rect = h
        .widget_rect(detail_splitter)
        .expect("detail splitter visible");
    assert!(
        splitter_rect.y >= grid_rect.bottom() - 4 && splitter_rect.bottom() <= detail_rect.y + 4,
        "splitter sits between table and detail: {splitter_rect:?} / {grid_rect:?} / {detail_rect:?}"
    );

    // Dialog texts show both title and message for source and translation.
    let source_title_rect = h
        .widget_rect(source_title_editor)
        .expect("source title visible");
    let source_message_rect = h
        .widget_rect(source_editor)
        .expect("source message visible");
    let target_title_rect = h
        .widget_rect(target_title_editor)
        .expect("target title visible");
    let target_message_rect = h
        .widget_rect(detail_editor)
        .expect("target message visible");
    assert!(source_title_rect.bottom() <= source_message_rect.y);
    assert!(target_title_rect.bottom() <= target_message_rect.y);
    assert!(source_title_rect.right() <= target_title_rect.x);
    assert!(source_message_rect.right() <= target_message_rect.x);
    assert_eq!(h.ui()[source_title_editor].text(), "Server busy");
    assert_eq!(
        h.ui()[source_editor].text(),
        "The server could not process the login. Please try again in a few seconds."
    );
    assert_eq!(h.ui()[target_title_editor].text(), "Server bezet");
    assert_eq!(
        h.ui()[detail_editor].text(),
        "De server kon de login niet verwerken. Probeer het straks nog een keer."
    );
    // Tab moves from the one-line title to the message below.
    h.focus_widget(target_title_editor);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.has_focus(detail_editor),
        "Tab goes from translation title to its message"
    );

    // Only the two chosen languages are shown until All Languages is checked.
    let captions = |h: &mut Harness<App>| -> Vec<String> {
        h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect()
    };
    assert_eq!(
        captions(&mut h),
        [
            "No.",
            "English Title",
            "English Message",
            "Dutch Title",
            "Dutch Message"
        ]
    );
    let grid_rect = h.widget_rect(grid).expect("grid visible");
    assert!(
        h.ui()[grid]
            .columns()
            .iter()
            .map(|c| c.get_width())
            .sum::<i32>()
            <= grid_rect.width + 12,
        "two language columns fit at 1024 without cut-off columns"
    );
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: doc.clone(),
        checked: true,
    }));
    let _ = h.render();
    assert_eq!(
        captions(&mut h).len(),
        9,
        "All Languages shows every language"
    );
    assert!(h.ui()[all_languages_check].is_checked());
    h.send(Msg::Strings(StringsMsg::AllLanguages {
        doc: doc.clone(),
        checked: false,
    }));
    let _ = h.render();
    assert_eq!(captions(&mut h).len(), 5);
    h.send(Msg::Strings(StringsMsg::TargetLanguage {
        doc: doc.clone(),
        row: 2,
    }));
    let _ = h.render();
    assert_eq!(
        captions(&mut h),
        [
            "No.",
            "English Title",
            "English Message",
            "Swedish Title",
            "Swedish Message"
        ],
        "choosing Swedish swaps the second language column"
    );
    let project = current_project(&h);
    let swedish = project_edf(&project, "strings/dat009.toml");
    assert_eq!(h.ui()[grid].cell(0, 3), swedish.lines[0]);
    assert_eq!(h.ui()[grid].cell(0, 4), swedish.lines[1]);

    // The splitter between table and boxes resizes the boxes and is remembered.
    let before_height = detail_rect.height;
    let from = bevel::Point::new(
        splitter_rect.x + splitter_rect.width / 2,
        splitter_rect.y + splitter_rect.height / 2,
    );
    h.drag(from, bevel::Point::new(from.x, from.y - 48));
    let _ = h.render();
    let _ = h.render();
    let _ = h.render();
    let after_rect = h.widget_rect(detail_group).expect("detail after drag");
    assert!(
        after_rect.height >= before_height + 24,
        "dragging the splitter up grows the boxes: {before_height} -> {}",
        after_rect.height
    );
    assert_eq!(
        h.app().settings.strings_detail_height,
        Some(after_rect.height),
        "splitter height is saved in settings"
    );
    // The boxes use the new height: their bottom is close to the pane bottom.
    let message_rect = h.widget_rect(detail_editor).expect("message editor");
    let warning_or_bottom = detail_rect.bottom().max(after_rect.bottom());
    assert!(
        message_rect.height > 80 && message_rect.bottom() + 42 >= warning_or_bottom,
        "message box fills the detail pane: {message_rect:?} in {after_rect:?}"
    );
}

#[test]
fn r4_translations_review_title_message_shortcuts_and_filtered_editing() {
    let Some((mut h, _temp, _hooks, _project)) =
        load_fixture_with("r4-tr-review-edit", |project| {
            let dutch = "strings/dat007.toml";
            let bytes = project
                .client_files
                .get(dutch)
                .cloned()
                .expect("Dutch dialog file");
            let mut edf = edf_project_from_toml(dutch, &bytes).expect("parse Dutch");
            // Row 0 message missing; row 1 title/message missing; row 5 title text, message missing.
            edf.lines[1].clear();
            edf.lines[2].clear();
            edf.lines[3].clear();
            edf.lines[5 * 2] = "Zeldzaam".to_owned();
            edf.lines[5 * 2 + 1] = String::new();
            let updated = edf_project_to_toml(&edf).expect("serialize Dutch");
            project.insert_client_file(dutch.to_owned(), updated);
        })
    else {
        eprintln!("skipping r4_translations_review_edit: test data is missing");
        return;
    };
    let doc = DocKey::Text("strings/dat005.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (grid, target_title_editor, detail_editor, untranslated_check, detail_group, splitter) = {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .expect("strings doc");
        (
            strings.grid,
            strings.target_title_editor,
            strings.detail_editor,
            strings.untranslated_check,
            strings.detail_group,
            strings.detail_splitter,
        )
    };
    let _ = (detail_group, splitter);
    let visible = |h: &Harness<App>| -> Vec<usize> {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .map(|strings| strings.visible.clone())
            .expect("strings visible")
    };
    let selected = |h: &Harness<App>| -> Option<usize> {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .and_then(|strings| strings.selected)
    };
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[target_title_editor].text(), "Server bezet");
    assert_eq!(h.ui()[detail_editor].text(), "");
    h.focus_widget(detail_editor);
    h.type_text("Probeer het later.");
    let _ = h.render();
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat007.toml").lines[1],
        "Probeer het later.",
        "typing goes into the message part"
    );
    // Both parts are filled: Ctrl+Enter moves to the next missing row.
    h.press_key(InputKey::Enter, command_modifiers());
    let _ = h.render();
    assert_eq!(selected(&h), Some(1), "moves to the next untranslated row");
    assert!(
        h.ui()[target_title_editor].text().is_empty() && h.ui()[detail_editor].text().is_empty(),
        "next row starts with empty title and message"
    );

    // Ctrl+Enter when one part is empty stays on the row and focuses that part.
    h.focus_widget(target_title_editor);
    h.type_text("Nog een titel");
    let _ = h.render();
    h.press_key(InputKey::Enter, command_modifiers());
    let _ = h.render();
    assert_eq!(selected(&h), Some(1));
    assert!(
        h.has_focus(detail_editor),
        "moves focus to the missing message"
    );
    assert!(
        status_message_text(&mut h).contains("message"),
        "status says which part is missing"
    );

    // Untranslated filter keeps the row visible while its missing text is typed.
    h.send(Msg::Strings(StringsMsg::UntranslatedFilter {
        doc: doc.clone(),
        checked: true,
    }));
    let _ = h.render();
    let count_before = visible(&h).len();
    assert!(visible(&h).contains(&1) && visible(&h).contains(&5));
    assert_eq!(h.ui()[grid].rows(), count_before);
    h.focus_widget(detail_editor);
    h.type_text("Een hele zin die in dezelfde rij landt.");
    for _ in 0..4 {
        let _ = h.render();
    }
    assert_eq!(
        selected(&h),
        Some(1),
        "the edited row stays selected while typing in the filter"
    );
    assert!(
        visible(&h).contains(&1),
        "the untranslated row does not vanish while typing"
    );
    assert_eq!(h.ui()[grid].rows(), count_before);
    assert_eq!(
        project_edf(&current_project(&h), "strings/dat007.toml").lines[3],
        "Een hele zin die in dezelfde rij landt.",
        "the whole sentence lands in the same row"
    );
    // Moving on drops the now-translated row from the filter.
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 1,
    }));
    let _ = h.render();
    assert!(
        !visible(&h).contains(&1),
        "row leaves the Untranslated filter only when moving on: {:?}",
        visible(&h)
    );
    assert_eq!(h.ui()[grid].rows() + 1, count_before);

    // Search filter: a match remains while its text is being edited, then leaves.
    h.send(Msg::Strings(StringsMsg::UntranslatedFilter {
        doc: doc.clone(),
        checked: false,
    }));
    let _ = h.render();
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: "Zeldzaam".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(visible(&h), vec![5]);
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    let _ = h.render();
    h.focus_widget(target_title_editor);
    h.press_key(InputKey::Char('a'), command_modifiers());
    h.type_text("Gewoon");
    let _ = h.render();
    assert!(
        visible(&h).contains(&5),
        "search filter keeps the row while typing in it"
    );
    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: 0,
    }));
    // Move on by clearing the search; then the row is no longer held.
    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: String::new(),
    }));
    let _ = h.render();
    assert!(selected(&h).is_some());
    let _ = untranslated_check;
}

#[test]
fn r4_translations_review_warnings_only_placeholders_and_client_specials() {
    // Commas, full stops and quotes are ordinary translated prose.
    assert!(
        crate::strings_doc::translation_warnings("Hello, friend. It's fine.", "Hallo vriend.")
            .is_empty()
    );
    let missing_placeholder = crate::strings_doc::translation_warnings("Hi %s", "Hallo");
    assert!(missing_placeholder.join(" ").contains("%s"));
    let missing_star = crate::strings_doc::translation_warnings("*Click here", "Klik hier");
    assert!(missing_star.join(" ").contains('*'));
    assert!(crate::strings_doc::translation_warnings("*Click here", "*Klik hier").is_empty());
    assert!(crate::strings_doc::translation_warnings("Hi [name]", "Hallo").is_empty());

    let Some((h, _temp, _hooks, project)) = load_fixture("r4-tr-review-warnings") else {
        eprintln!("skipping r4_translations_review_warnings: test data is missing");
        return;
    };
    let files = [
        ("dat005", "dat007", true, "Dutch dialogs"),
        ("dat005", "dat009", true, "Swedish dialogs"),
        ("dat006", "dat008", false, "Dutch UI"),
        ("dat006", "dat010", false, "Swedish UI"),
    ];
    let mut total = 0usize;
    for (source_stem, target_stem, paired, label) in files {
        let source = project_edf(&project, &format!("strings/{source_stem}.toml")).lines;
        let target = project_edf(&project, &format!("strings/{target_stem}.toml")).lines;
        let mut source_warnings = 0usize;
        if paired {
            for row in 0..source.len() / 2 {
                for part in 0..2 {
                    let index = row * 2 + part;
                    let src = source.get(index).map(String::as_str).unwrap_or("");
                    let trg = target.get(index).map(String::as_str).unwrap_or("");
                    if !trg.trim().is_empty() {
                        source_warnings += crate::strings_doc::translation_warnings(src, trg).len();
                    }
                }
            }
        } else {
            for index in 0..source.len() {
                let src = source.get(index).map(String::as_str).unwrap_or("");
                let trg = target.get(index).map(String::as_str).unwrap_or("");
                if !trg.trim().is_empty() {
                    source_warnings += crate::strings_doc::translation_warnings(src, trg).len();
                }
            }
        }
        assert!(
            source_warnings <= 5,
            "{label}: a handful of warnings, not hundreds: {source_warnings}"
        );
        total += source_warnings;
    }
    assert!(
        total <= 10,
        "real Dutch and Swedish files warn a handful, not hundreds: {total}"
    );
    let _ = h;
}

#[test]
fn r4_translations_review_real_file_warning_count_is_reported() {
    let Some((_h, _temp, _hooks, project)) = load_fixture("r4-tr-review-count") else {
        eprintln!("skipping r4_translations_review_count: test data is missing");
        return;
    };
    let mut counts = Vec::new();
    for (source_stem, target_stem, paired) in [
        ("dat005", "dat007", true),
        ("dat005", "dat009", true),
        ("dat006", "dat008", false),
        ("dat006", "dat010", false),
    ] {
        let source = project_edf(&project, &format!("strings/{source_stem}.toml")).lines;
        let target = project_edf(&project, &format!("strings/{target_stem}.toml")).lines;
        let mut count = 0usize;
        let total = if paired {
            source.len() / 2
        } else {
            source.len()
        };
        for row in 0..total {
            if paired {
                for part in 0..2 {
                    let index = row * 2 + part;
                    let src = source.get(index).map(String::as_str).unwrap_or("");
                    let trg = target.get(index).map(String::as_str).unwrap_or("");
                    if !trg.trim().is_empty() {
                        count += crate::strings_doc::translation_warnings(src, trg).len();
                    }
                }
            } else {
                let src = source.get(row).map(String::as_str).unwrap_or("");
                let trg = target.get(row).map(String::as_str).unwrap_or("");
                if !trg.trim().is_empty() {
                    count += crate::strings_doc::translation_warnings(src, trg).len();
                }
            }
        }
        counts.push(format!("{source_stem}->{target_stem}={count}"));
    }
    eprintln!("real translation warnings: {}", counts.join(", "));
}

#[test]
fn r4_help_review_source_fills_height_and_width_left_by_preview() {
    let mut widths = Vec::new();
    for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks, _project)) = load_fixture_at(
            &format!("r4-help-layout-{width}"),
            width as u32,
            height as u32,
        ) else {
            eprintln!("skipping r4_help_review_layout: test data is missing");
            return;
        };
        let main_form = h.app().form;
        h.ui().set_form_size(main_form, width, height);
        let _ = h.render();
        let doc = DocKey::Text("help/index.txt".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let (memo, scroll, canvas) = {
            let help = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.help.as_ref())
                .expect("help document");
            (help.memo, help.scroll, help.canvas)
        };
        let memo_rect = h.widget_rect(memo).expect("source memo visible");
        let scroll_rect = h.widget_rect(scroll).expect("preview scroll visible");
        let canvas_rect = h.widget_rect(canvas).expect("preview canvas visible");
        assert!(
            memo_rect.bottom().abs_diff(scroll_rect.bottom()) <= 2,
            "{width}: source box fills the page height: {memo_rect:?} vs {scroll_rect:?}"
        );
        // The preview keeps the game window's fixed width while the source takes the rest.
        assert!(
            (440..=480).contains(&canvas_rect.width),
            "{width}: preview stays near the game width: {canvas_rect:?}"
        );
        widths.push((width, memo_rect.width, canvas_rect.width));
    }
    assert!(
        widths[1].1 > widths[0].1 + 500,
        "source grows with the window while preview stays fixed: {widths:?}"
    );
}

#[test]
fn r5_strings_detail_editors_use_the_space_under_the_text() {
    let Some((mut h, _temp, _hooks, _project)) =
        open_review_project("r5-strings-detail-space", 1024, 768)
    else {
        eprintln!(
            "skipping r5_strings_detail_editors_use_the_space_under_the_text: test data is missing"
        );
        return;
    };
    for (file, grouped) in [
        ("strings/dat001.toml", false),
        ("strings/dat005.toml", true),
    ] {
        let doc = DocKey::Text(file.to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let (group, editor, source_editor, used_by) = {
            let strings = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.strings.as_ref())
                .expect("strings doc");
            (
                strings.detail_group,
                strings.detail_editor,
                strings.source_editor,
                strings.used_by_label,
            )
        };
        let group_rect = h.widget_rect(group).expect("detail group visible");
        let mut editors = vec![h.widget_rect(editor).expect("detail editor visible")];
        if grouped {
            editors.push(h.widget_rect(source_editor).expect("source editor visible"));
        }
        let lowest = editors
            .iter()
            .map(|rect| rect.bottom())
            .max()
            .expect("editor visible");
        let used_by_rect = h.widget_rect(used_by).expect("Used By label visible");
        let used_gap = used_by_rect.y - lowest;
        assert!(
            (0..=8).contains(&used_gap),
            "{file} ({grouped}): the edit boxes meet the Used By detail line instead of leaving an empty strip: gap {used_gap}, group {group_rect:?}, editors {editors:?}, used by {used_by_rect:?}"
        );
        let bottom_gap = group_rect.bottom() - used_by_rect.bottom();
        assert!(
            (0..=12).contains(&bottom_gap),
            "{file} ({grouped}): the Used By line sits at the bottom of the detail group: gap {bottom_gap}, group {group_rect:?}, used by {used_by_rect:?}"
        );
    }
}
