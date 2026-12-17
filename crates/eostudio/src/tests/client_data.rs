use super::harness::*;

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
    let server_files = read_tree(&server);
    let mut project =
        Project::from_preset("0.0.28", "M6 A Test Project", "0.0.28").expect("preset");
    vanilla::import(&server_files, &mut project).expect("import vanilla");
    let client_files = read_client_tree(&client_dir);
    client::import(&client_files, &mut project).expect("import client");
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    load_project(&mut h, &project_dir);
    let project = h.app().open.as_ref().expect("open").project.clone();
    Some((h, temp, hooks, project))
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
        initial_text >= initial_grid - 58 - 32,
        "Text column ({initial_text}) fills grid ({initial_grid})"
    );
    assert!(
        initial_text <= initial_grid - 58 - 16,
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
        wide_text >= wide_grid - 58 - 32,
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
    assert_eq!(
        text_column(&mut h),
        initial_text - 16,
        "the vertical scrollbar shrinks the fill column instead of adding a horizontal bar"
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
    let Some((mut h, temp, _hooks, _project)) = load_fixture("m6-a-edf-export") else {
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
    let mut fresh = Project::from_preset("0.0.28", "M6 A Reimport", "0.0.28").expect("preset");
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
        .filter(|link| h.widget_rect(*link).is_some())
        .collect();
    assert_eq!(dialog_links.len(), links.len());
    let captions: Vec<String> = dialog_links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        captions
            .iter()
            .any(|caption| { caption.contains("buttons:") && caption.contains("Back to index") }),
        "linking page and line are listed: {captions:?}"
    );
    save_app_screenshot(&mut h, "m6-a-help-delete-dialog.png");

    // Clicking a linking page opens it at the linking line.
    let buttons_link = captions
        .iter()
        .position(|caption| caption.starts_with("buttons:"))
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
    let delete_button = button_with_caption(&mut h, "Delete").expect("Delete button");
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
    let Some((mut h, temp, _hooks, _project)) = load_fixture("m6-a-cycle") else {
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
    let mut fresh = Project::from_preset("0.0.28", "M6 A Reimport", "0.0.28").expect("preset");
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
        .expect("client import keeps unmodelled files under passthrough/client/");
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
