//! Start page tests: open-project dashboard, welcome page, refresh throttling,
//! quick create, recent documents, Git and build results, plus review pictures.

use super::harness::*;

use std::path::Path;

use crate::msg::StartMsg;

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn wait_open(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    settle(h);
}

fn write_settings(config: &Path, settings: &Settings) {
    fs::create_dir_all(config).expect("create config directory");
    fs::write(
        config.join("settings.toml"),
        toml::to_string(settings).expect("serialize settings"),
    )
    .expect("write settings");
}

fn open_empty_project(label: &str) -> (Harness<App>, TempDir, TestHooks, PathBuf) {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Empty Project").expect("preset");
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_open(&mut h);
    (h, temp, hooks, project_dir)
}

#[test]
fn start_page_dashboard_actions_recent_documents_problems_git_quick_create() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping start_page_dashboard_actions: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping start_page_dashboard_actions: client test data is missing");
        return;
    };
    let temp = TempDir::new("r5-start-dashboard");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| {
            m47_v1_sorted_keys(&project, "items")
                .into_iter()
                .find(|key| {
                    items
                        .get(key)
                        .is_some_and(|record| record_icon(&project, "items", record).is_some())
                })
        })
        .expect("item with a graphic");
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    let encoded = crate::documents::encode_document_key(&doc);
    let missing = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("gone_forever").expect("key"),
    };
    let project_key = Settings::project_key(&project_dir);
    let mut settings = Settings {
        reopen_last_project: false,
        ..Default::default()
    };
    settings.add_recent(&project_dir.to_string_lossy());
    settings.project_recent_documents.insert(
        project_key.clone(),
        vec![encoded, crate::documents::encode_document_key(&missing)],
    );
    write_settings(&config, &settings);

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_open(&mut h);

    let page = h.app().start_page.clone().expect("start page open");
    assert!(h.app().empty_panel.is_some());
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(crate::shell::welcome::EMPTY_WORKSPACE_ID)
    );

    // Recent documents: icon, name and kind, filtered by existence.
    {
        let list = page.recent_list;
        assert_eq!(h.ui()[list].len(), 1, "one recent document");
        let item = h.ui()[list].item(0);
        let expected_name = document_title(Some(&project), &doc);
        assert_eq!(item.text(0), expected_name);
        assert_eq!(item.text(1), "Item");
        assert!(h.ui()[list].images().is_some());
        assert_eq!(
            h.ui()[list].len(),
            1,
            "a missing record in settings is left out"
        );
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        let entry = h
            .app()
            .start_state
            .model
            .recent_docs
            .first()
            .cloned()
            .expect("recent document");
        assert!(
            entry.thumb.is_some(),
            "record icon key comes from its schema role"
        );
        assert!(
            entry.thumb_image.is_some(),
            "the record picture is shown once the thumbnail arrives"
        );
        let base_icons = eostudio::icons::image_list().len();
        assert!(
            h.ui()[list]
                .images()
                .map(|images| images.len())
                .unwrap_or(0)
                > base_icons,
            "Recent Documents uses the record thumbnail image list slot"
        );
    }

    // Problems: severity counts and clickable first rows.
    {
        assert!(h.ui()[page.error_link].caption().starts_with("Errors ("));
        assert!(
            h.ui()[page.warning_link]
                .caption()
                .starts_with("Warnings (")
        );
        assert!(h.ui()[page.info_link].caption().starts_with("Info ("));
        let total = h.app().problem_state.all().len();
        assert!(total > 0, "the full project has validation problems");
        for (link, severity, expected) in [
            (page.error_link, 0u8, "error"),
            (page.warning_link, 1, "warning"),
            (page.info_link, 2, "info"),
        ] {
            h.send(Msg::Menu(MenuMsg::ShowStartPage));
            settle(&mut h);
            h.click_widget(link);
            settle(&mut h);
            let state = &h.app().problem_state;
            assert_eq!(state.show_error, severity == 0);
            assert_eq!(state.show_warning, severity == 1);
            assert_eq!(state.show_info, severity == 2);
            assert!(state.rule_filter.is_none());
            assert!(
                !state.view.is_empty(),
                "the {expected} filter shows {expected} findings"
            );
            assert!(
                state.view.iter().all(|row| {
                    matches!(
                        (row.problem.severity, severity),
                        (Severity::Error, 0) | (Severity::Warning, 1) | (Severity::Info, 2)
                    )
                }),
                "the {expected} filter only shows {expected} rows"
            );
            let dock = h.app().dock;
            assert_eq!(
                h.ui()[dock].is_panel_active(crate::shell::dock::PROBLEMS_ID),
                Some(true),
                "clicking a severity count opens Problems"
            );
        }
        let checks = [
            (page.error_link, 0u8),
            (page.warning_link, 1),
            (page.info_link, 2),
        ];
        for (link, severity) in checks {
            h.send(Msg::Menu(MenuMsg::ShowStartPage));
            settle(&mut h);
            h.click_widget(link);
            settle(&mut h);
            let state = &h.app().problem_state;
            let expected = [severity == 0, severity == 1, severity == 2];
            assert_eq!(
                [state.show_error, state.show_warning, state.show_info],
                expected
            );
        }
        h.send(Msg::Menu(MenuMsg::ShowStartPage));
        settle(&mut h);
        let visible_links = page
            .problem_links
            .iter()
            .filter(|link| h.ui()[**link].is_visible())
            .count();
        assert!(visible_links >= 1, "first problems are listed");
        let rows = h.app().start_state.model.problem_rows.clone();
        assert!(
            rows.iter()
                .any(|row| row.location.contains("Castle maze (8 places)")),
            "the Start page uses the Problems panel's grouped rows: {rows:?}"
        );
        let mut seen = std::collections::BTreeSet::new();
        for row in &rows {
            assert!(
                seen.insert((row.location.clone(), row.message.clone())),
                "a grouped problem row is not repeated: {rows:?}"
            );
            assert!(
                !row.location.contains("(180,80)"),
                "grouped map rows do not show a single tile: {rows:?}"
            );
        }
        let model = &h.app().start_state.model;
        let problem_index = model
            .problems
            .iter()
            .position(|problem| {
                matches!(
                    problem.location,
                    Location::Record { .. } | Location::Map { .. }
                )
            })
            .expect("a record or map problem");
        let link = page.problem_links[problem_index];
        h.click_widget(link);
        settle(&mut h);
        assert!(
            !h.app().documents.is_empty(),
            "clicking a problem goes to its place"
        );
    }

    // Opening a document records it as recent; closing all shows the Start page again.
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    let list = h.app().start_page.as_ref().expect("start page").recent_list;
    let row = (0..h.ui()[list].len())
        .find(|row| h.ui()[list].item(*row).text(1) == "Item")
        .expect("opened item is recent");
    h.focus_widget(list);
    h.ui()[list].set_selected(Some(row));
    settle(&mut h);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert!(
        h.app().documents.iter().any(|document| document.key == doc),
        "Enter on a recent document opens it"
    );

    // Git: without a repository one line with Create Repository…, then branch and changes.
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    let page = h.app().start_page.clone().expect("start page");
    assert!(h.ui()[page.git_init_link].is_visible());
    assert_eq!(
        h.ui()[page.git_init_link].caption(),
        "Create Repository\u{2026}"
    );
    assert!(!h.ui()[page.git_branch_link].is_visible());
    h.click_widget(page.git_init_link);
    settle(&mut h);
    assert!(
        h.app().git.repo_root.is_some(),
        "Create Repository initializes Git"
    );
    h.send(Msg::Start(StartMsg::Tick));
    settle(&mut h);
    assert!(h.ui()[page.git_branch_link].is_visible());
    assert!(!h.ui()[page.git_init_link].is_visible());
    assert!(
        h.ui()[page.git_branch_link]
            .caption()
            .starts_with("Branch: ")
    );
    assert!(h.ui()[page.git_changes_link].is_visible());
    h.click_widget(page.git_branch_link);
    settle(&mut h);
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].is_panel_active(crate::shell::dock::GIT_ID),
        Some(true),
        "clicking Git opens the Git panel"
    );

    // Quick create: four largest tables then Map and Quest, with schema icons.
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    let page = h.app().start_page.clone().expect("start page");
    let actions = h.app().start_state.model.quick_actions.clone();
    assert_eq!(actions.len(), 6);
    let mut by_count: Vec<(String, usize)> = project
        .tables
        .iter()
        .map(|(table, records)| (table.clone(), records.len()))
        .collect();
    by_count.sort_by(|left, right| {
        right
            .1
            .cmp(&left.1)
            .then_with(|| {
                crate::shell::project_tree::table_order_rank(&left.0)
                    .cmp(&crate::shell::project_tree::table_order_rank(&right.0))
            })
            .then_with(|| {
                crate::display::table_title(&left.0).cmp(&crate::display::table_title(&right.0))
            })
    });
    let top: Vec<String> = by_count
        .into_iter()
        .take(4)
        .map(|(table, _)| table)
        .collect();
    let action_tables: Vec<String> = actions
        .iter()
        .take(4)
        .map(|action| match action {
            crate::shell::start::QuickAction::Table(table) => table.clone(),
            _ => panic!("table expected"),
        })
        .collect();
    assert_eq!(action_tables, top, "quick create uses the largest tables");
    assert!(matches!(actions[4], crate::shell::start::QuickAction::Map));
    assert!(matches!(
        actions[5],
        crate::shell::start::QuickAction::Quest
    ));
    assert_eq!(
        h.ui()[page.quick_buttons[0]].caption(),
        format!(
            "New {}\u{2026}",
            crate::display::table_singular_title(&top[0])
        )
    );
    assert!(h.ui()[page.quick_buttons[0]].is_enabled());

    // Map quick create uses the existing New Map dialog.
    h.click_widget(page.quick_buttons[4]);
    settle(&mut h);
    assert!(h.app().new_map_dialog.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().new_map_dialog.is_none());
    // Quest quick create uses the existing New Quest dialog.
    let page = h.app().start_page.clone().expect("start page");
    h.click_widget(page.quick_buttons[5]);
    settle(&mut h);
    assert!(h.app().new_quest_dialog.is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.app().new_quest_dialog.is_none());
    // A record quick create creates and opens a record.
    let page = h.app().start_page.clone().expect("start page");
    let before = h
        .app()
        .open
        .as_ref()
        .expect("project")
        .project
        .tables
        .get(&top[0])
        .map_or(0, |records| records.len());
    let docs_before = h.app().documents.len();
    h.click_widget(page.quick_buttons[0]);
    settle(&mut h);
    let after = h
        .app()
        .open
        .as_ref()
        .expect("project")
        .project
        .tables
        .get(&top[0])
        .map_or(0, |records| records.len());
    assert_eq!(after, before + 1, "quick create adds a record");
    assert_eq!(h.app().documents.len(), docs_before + 1);
    let created_key = h
        .app()
        .documents
        .last()
        .expect("created document")
        .key
        .clone();
    assert!(matches!(
        &created_key,
        DocKey::Record { table, .. } if table == &top[0]
    ));
    let expected_id = created_key.panel_id();
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(expected_id.as_str())
    );
    let recent_in_memory = h.app().settings.recent_documents_for(&project_key);
    assert!(
        recent_in_memory.contains(&crate::documents::encode_document_key(&created_key)),
        "opened documents are remembered in memory: {recent_in_memory:?}"
    );

    // Switching tabs records recent documents in memory but writes no settings.
    let second_key = DocKey::Record {
        table: top[0].clone(),
        key: h
            .app()
            .open
            .as_ref()
            .expect("project")
            .project
            .tables
            .get(&top[0])
            .and_then(|records| records.keys().next().cloned())
            .expect("record for second tab"),
    };
    h.send(Msg::Document(DocumentMsg::Open(second_key.clone())));
    settle(&mut h);
    let saves_before_tabs = h.app().settings_save_count;
    for _ in 0..3 {
        h.send(Msg::Document(DocumentMsg::Activate(created_key.clone())));
        settle(&mut h);
        h.send(Msg::Document(DocumentMsg::Activate(second_key.clone())));
        settle(&mut h);
    }
    assert_eq!(
        h.app().settings_save_count,
        saves_before_tabs,
        "tab changes do not write settings"
    );
    let recent_in_memory = h.app().settings.recent_documents_for(&project_key);
    assert!(
        recent_in_memory.contains(&crate::documents::encode_document_key(&second_key)),
        "the newly active document is remembered in memory: {recent_in_memory:?}"
    );
    h.send(Msg::Dock(crate::msg::DockMsg::LayoutChanged));
    settle(&mut h);
    assert_eq!(
        h.app().settings_save_count,
        saves_before_tabs + 1,
        "a layout save writes settings once"
    );
    let loaded = Settings::load();
    let recent_saved = loaded.recent_documents_for(&project_key);
    assert!(
        recent_saved.contains(&crate::documents::encode_document_key(&created_key))
            && recent_saved.contains(&crate::documents::encode_document_key(&second_key)),
        "opened documents are persisted with the workspace/layout: {recent_saved:?}"
    );

    // Build targets list has every target and Not built yet before building.
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    let page = h.app().start_page.clone().expect("start page");
    let build_list = page.build_list;
    assert_eq!(h.ui()[build_list].len(), 5);
    for row in 0..5 {
        assert_eq!(h.ui()[build_list].item(row).text(1), "Not built yet");
    }
    assert!(h.ui()[page.build_button].is_enabled());
}

#[test]
fn start_page_recent_documents_name_each_kind_and_show_graphics_thumbnails() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping start_page_recent_documents_name_each_kind: server data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping start_page_recent_documents_name_each_kind: client data is missing");
        return;
    };
    let temp = TempDir::new("r5-start-recent-kinds");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (gfx_file, entry_id) = project
        .graphics
        .files
        .keys()
        .find_map(|file| {
            let ids = project.gfx_ids(file);
            let entry = eostudio_core::gfx_lib::group_entries(file, &ids)
                .into_iter()
                .find(|entry| {
                    !entry.resources.is_empty()
                        && entry
                            .primary_resource(file)
                            .is_some_and(|resource| ids.contains(&resource))
                })?;
            Some((file.clone(), entry.id))
        })
        .expect("a graphics library with an entry");
    let help_file = project
        .client_files
        .keys()
        .find(|file| file.starts_with("help/") && file.ends_with(".txt"))
        .cloned()
        .expect("a help page in the imported client project");
    let string_file = project
        .client_files
        .keys()
        .find(|file| file.starts_with("strings/") && file.ends_with(".toml"))
        .cloned();
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");

    let mut docs = vec![
        (DocKey::Gfx(gfx_file.clone()), "Graphics"),
        (
            DocKey::GfxSheet {
                file: gfx_file.clone(),
                id: entry_id,
            },
            "Graphic Sheet",
        ),
        (
            DocKey::GfxPaint {
                file: gfx_file.clone(),
                id: entry_id,
            },
            "Paint",
        ),
        (DocKey::Formulas, "Formulas"),
        (DocKey::Schema("items".to_owned()), "Schema"),
        (DocKey::Text(help_file), "Help Page"),
        (
            DocKey::Record {
                table: "items".to_owned(),
                key: item_key,
            },
            "Item",
        ),
    ];
    if let Some(file) = string_file {
        docs.push((DocKey::Text(file), "String Table"));
    }
    let project_key = Settings::project_key(&project_dir);
    let mut settings = Settings {
        reopen_last_project: false,
        ..Default::default()
    };
    settings.add_recent(&project_dir.to_string_lossy());
    let encoded: Vec<String> = docs
        .iter()
        .map(|(key, _)| crate::documents::encode_document_key(key))
        .collect();
    settings
        .project_recent_documents
        .insert(project_key, encoded);
    write_settings(&config, &settings);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_open(&mut h);
    for (key, expected) in &docs {
        let entry = h
            .app()
            .start_state
            .model
            .recent_docs
            .iter()
            .find(|entry| &entry.key == key)
            .unwrap_or_else(|| panic!("recent document for {key:?}"));
        assert_eq!(&entry.kind, expected, "kind for {key:?}");
    }

    // The graphics library has a ready thumbnail for the entry; a sheet or
    // Paint document of that graphic uses it without asking for another decode.
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Gfx(
        gfx_file.clone(),
    ))));
    settle(&mut h);
    w2_settle_thumbs(&mut h);
    settle(&mut h);
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::Gfx(gfx_file.clone()))
            .and_then(|document| document.gfx.as_ref())
            .is_some_and(|gfx| gfx.image_indices.contains_key(&entry_id)),
        "the graphics library has a ready entry thumbnail"
    );
    h.send(Msg::Document(DocumentMsg::Open(DocKey::GfxSheet {
        file: gfx_file.clone(),
        id: entry_id,
    })));
    settle(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::GfxPaint {
        file: gfx_file.clone(),
        id: entry_id,
    })));
    settle(&mut h);
    w2_settle_thumbs(&mut h);
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    let pending = h
        .app()
        .ref_ui
        .service()
        .map_or(0, |service| service.pending_len());
    assert_eq!(pending, 0, "the Start page does not decode new thumbnails");
    for key in [
        DocKey::GfxSheet {
            file: gfx_file.clone(),
            id: entry_id,
        },
        DocKey::GfxPaint {
            file: gfx_file.clone(),
            id: entry_id,
        },
    ] {
        let entry = h
            .app()
            .start_state
            .model
            .recent_docs
            .iter()
            .find(|entry| entry.key == key)
            .unwrap_or_else(|| panic!("recent document for {key:?}"));
        assert!(
            entry.thumb_image.is_some(),
            "{key:?} uses the ready graphics thumbnail"
        );
    }
}

#[test]
fn start_page_multi_target_build_reports_each_target_truthfully() {
    let temp = TempDir::new("r5-start-multi-build");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Two Targets").expect("preset");
    project
        .manifest
        .targets
        .retain(|name, _| matches!(name.as_str(), "client" | "vanilla" | "eoserv"));
    project
        .manifest
        .targets
        .get_mut("vanilla")
        .expect("vanilla target")
        .output = "blocked_output".to_owned();
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    fs::write(project_dir.join("blocked_output"), b"not a folder").expect("block output folder");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_open(&mut h);
    h.send(Msg::Menu(MenuMsg::BuildAll));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let _ = h.wait_for_message(Duration::from_millis(50));
        let done = h.app().build_state.active_token.is_none()
            && h.app().build_state.target_results.contains_key("client");
        if done {
            break;
        }
        assert!(Instant::now() < deadline, "build did not finish");
    }
    settle(&mut h);
    let results = &h.app().build_state.target_results;
    let client = results.get("client").expect("client result");
    let vanilla = results.get("vanilla").expect("vanilla result");
    let eoserv = results.get("eoserv").expect("eoserv result");
    assert!(
        client.outcome.starts_with("Built, "),
        "first target built: {}",
        client.outcome
    );
    assert_eq!(vanilla.outcome, "Failed", "failing target is Failed");
    assert_eq!(
        eoserv.outcome, "Not reached",
        "a target after the failure is not reported as built or failed"
    );
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    h.send(Msg::Start(StartMsg::Tick));
    settle(&mut h);
    let page = h.app().start_page.clone().expect("start page");
    let list = page.build_list;
    let mut statuses = Vec::new();
    for index in 0..h.ui()[list].len() {
        let item = h.ui()[list].item(index);
        statuses.push((item.text(0).to_owned(), item.text(2).to_owned()));
    }
    let status_of = |label: &str| {
        statuses
            .iter()
            .find(|(target, _)| target == label)
            .map(|(_, status)| status.as_str())
            .expect("target row")
    };
    assert!(
        status_of("Client").starts_with("Built, "),
        "client row shows what it built"
    );
    assert_eq!(status_of("Vanilla Server"), "Failed");
    assert_eq!(status_of("EOSERV Server"), "Not reached");
}

#[test]
fn start_page_panels_are_content_sized_and_problems_use_available_height() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-content-layout");
    let page = h.app().start_page.clone().expect("start page");
    let mut model = h.app().start_state.model.clone();
    model.recent_docs = (0..12)
        .map(|index| crate::shell::start::RecentDocEntry {
            key: DocKey::Record {
                table: "items".to_owned(),
                key: Key::new(format!("item_{index}")).expect("key"),
            },
            name: format!("Item {index}"),
            kind: "Item".to_owned(),
            icon: 0,
            thumb: None,
            thumb_image: None,
        })
        .collect();
    model.build_targets = (0..12)
        .map(|index| crate::shell::start::BuildTargetEntry {
            name: format!("target_{index}"),
            label: format!("Target {index}"),
            status: None,
        })
        .collect();
    model.problem_rows = (0..30)
        .map(|index| crate::shell::start::StartProblemRow {
            severity: Severity::Error,
            location: format!("Map {index} (3 places)"),
            message: format!("Problem {index}"),
        })
        .collect();
    model.problems = vec![
        h.app()
            .problem_state
            .all()
            .first()
            .cloned()
            .unwrap_or_else(|| Problem {
                severity: Severity::Error,
                code: "test",
                location: Location::File {
                    path: "test".to_owned(),
                },
                message: "Problem".to_owned(),
            }),
    ];

    let geometry_at = |h: &mut Harness<App>, width: i32, height: i32| {
        let mut geom = crate::shell::start::StartGeometry::default();
        crate::shell::start::layout_and_apply(h.ui(), &page, &model, &mut geom, width, height);
        geom
    };
    let wide = geometry_at(&mut h, 1800, 980);
    // geom.panel_rects is in PanelKind order: Recent, Quick, Problems, Git,
    // Build, Shortcuts.
    let recent = wide.panel_rects[0];
    let problems = wide.panel_rects[2];
    let build = wide.panel_rects[4];
    let shortcuts = wide.panel_rects[5];
    assert_eq!(
        wide.problem_visible_rows, 30,
        "a 1920 window fits all grouped problems"
    );
    assert!(
        recent.3 < 340,
        "Recent Documents grows to 10 rows, not the whole window: {}",
        recent.3
    );
    assert!(
        build.3 < 380,
        "Build Targets grows to 8 rows, not the whole window: {}",
        build.3
    );
    assert!(
        shortcuts.3 < 160,
        "Shortcuts stays compact: {}",
        shortcuts.3
    );
    assert!(
        recent.3 < 980 - 300 && build.3 < 980 - 300,
        "panels are content-sized instead of stretched to the viewport"
    );
    assert!(
        problems.3 > recent.3,
        "Problems shows all 30 grouped rows at 1920"
    );

    let tall = geometry_at(&mut h, 1800, 1800);
    assert_eq!(tall.panel_rects[4], build, "Build stays content-sized");
    assert_eq!(
        tall.panel_rects[5], shortcuts,
        "Shortcuts stays content-sized"
    );

    let small = geometry_at(&mut h, 360, 260);
    assert_eq!(
        small.problem_visible_rows, 3,
        "a small window keeps three problem rows"
    );

    h.ui().set_font(large_font());
    let large = geometry_at(&mut h, 1800, 980);
    assert!(
        large.panel_rects[4].3 > build.3,
        "a large font grows the Build list height for its header and rows"
    );
}

#[test]
fn start_page_git_checking_state_offers_no_repository_link() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-git-checking");
    let page = h.app().start_page.clone().expect("start page");
    let mut model = h.app().start_state.model.clone();
    model.git = Some(crate::shell::start::GitSummary::Checking);
    let mut geom = crate::shell::start::StartGeometry::default();
    crate::shell::start::layout_and_apply(h.ui(), &page, &model, &mut geom, 1024, 768);
    assert!(!h.ui()[page.git_init_link].is_visible());
    assert!(!h.ui()[page.git_branch_link].is_visible());
    assert!(!h.ui()[page.git_changes_link].is_visible());
    assert!(h.ui()[page.git_note].is_visible());
    assert_eq!(h.ui()[page.git_note].caption(), "Checking Git...");

    model.git = Some(crate::shell::start::GitSummary::NoRepo {
        git_available: true,
    });
    crate::shell::start::layout_and_apply(h.ui(), &page, &model, &mut geom, 1024, 768);
    assert!(h.ui()[page.git_init_link].is_visible());
    assert!(!h.ui()[page.git_note].is_visible());
}

#[test]
fn start_page_tab_order_moves_left_to_right_and_reaches_every_control() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-tab");
    let page = h.app().start_page.clone().expect("start page");
    let mut names = Vec::new();
    h.focus_widget(page.quick_buttons[0]);
    settle(&mut h);
    for _ in 0..16 {
        let Some(id) = h.ui().focused() else {
            break;
        };
        let mut name = String::new();
        for button in h.widgets::<Button<Msg>>() {
            if button.id() == id {
                name = h.accessible(button).map(|a| a.name).unwrap_or_default();
                break;
            }
        }
        if name.is_empty() {
            for link in h.widgets::<bevel::LinkLabel<Msg>>() {
                if link.id() == id {
                    name = h.accessible(link).map(|a| a.name).unwrap_or_default();
                    break;
                }
            }
        }
        if name.is_empty() {
            for list in h.widgets::<bevel::ListView<Msg>>() {
                if list.id() == id {
                    name = h.accessible(list).map(|a| a.name).unwrap_or_default();
                    break;
                }
            }
        }
        if name.is_empty() {
            break;
        }
        names.push(name);
        h.press_key(InputKey::Tab, Modifiers::NONE);
        settle(&mut h);
        if names.len() > 1 && h.ui().focused() == Some(page.quick_buttons[0].id()) {
            break;
        }
    }
    assert!(
        names.starts_with(&[
            "New Item\u{2026}".to_owned(),
            "New NPC\u{2026}".to_owned(),
            "New Spell\u{2026}".to_owned(),
            "New Class\u{2026}".to_owned(),
            "New Map\u{2026}".to_owned(),
            "New Quest\u{2026}".to_owned(),
        ]),
        "quick-create buttons tab in visual order: {names:?}"
    );
    let tail = &names[6..];
    assert!(
        tail.contains(&"Create Repository\u{2026}".to_owned()),
        "Tab reaches Git actions: {names:?}"
    );
    assert!(
        tail.contains(&"Build Targets".to_owned()) && tail.contains(&"Build".to_owned()),
        "Tab reaches the build list and button: {names:?}"
    );
    let git_index = tail
        .iter()
        .position(|name| name == "Create Repository\u{2026}")
        .expect("git control");
    let build_index = tail
        .iter()
        .position(|name| name == "Build Targets")
        .expect("build list");
    assert!(
        git_index < build_index,
        "the right column follows the left column: {names:?}"
    );
}

#[test]
fn start_page_build_button_records_target_result() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-build");
    let page = h.app().start_page.clone().expect("start page");
    let list = page.build_list;
    assert_eq!(h.ui()[list].item(0).text(2), "");
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(crate::shell::welcome::EMPTY_WORKSPACE_ID)
    );
    h.click_widget(page.build_button);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let _ = h.wait_for_message(Duration::from_millis(50));
        let done = h.app().build_state.target_results.contains_key("client")
            && h.app().build_state.active_token.is_none();
        if done {
            break;
        }
        assert!(Instant::now() < deadline, "build did not finish");
    }
    settle(&mut h);
    let status = h
        .app()
        .build_state
        .target_results
        .get("client")
        .cloned()
        .expect("client build status");
    assert!(
        status.outcome.starts_with("Built, "),
        "result says what was built: {}",
        status.outcome
    );
    let parts: Vec<u32> = status
        .time
        .split(':')
        .filter_map(|part| part.parse().ok())
        .collect();
    assert_eq!(parts.len(), 3, "build time is HH:MM:SS: {}", status.time);
    let built_secs = i64::from(parts[0]) * 3600 + i64::from(parts[1]) * 60 + i64::from(parts[2]);
    let now = bevel::Time::now();
    let now_secs = i64::from(now.hour) * 3600 + i64::from(now.minute) * 60 + i64::from(now.second);
    let diff = (built_secs - now_secs).rem_euclid(86_400);
    assert!(
        diff.min(86_400 - diff) <= 5,
        "build time {built_secs}s is local time near {now_secs}s"
    );
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    h.send(Msg::Start(StartMsg::Tick));
    settle(&mut h);
    let page = h.app().start_page.clone().expect("start page");
    let list = page.build_list;
    let row = (0..h.ui()[list].len())
        .find(|row| h.ui()[list].item(*row).text(0) == "Client")
        .expect("client row");
    assert_eq!(h.ui()[list].item(row).text(1), status.time);
    assert!(h.ui()[list].item(row).text(2).starts_with("Built"));
}

#[test]
fn start_page_refreshes_only_while_visible_and_at_a_bounded_rate() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-refresh");
    // Let any one-shot scheduled by the project-open data settle, then check idle.
    h.run_timers_after(Duration::from_millis(400));
    settle(&mut h);
    let start_count = h.app().start_refresh_count;
    assert!(start_count >= 1, "the start page refreshed when shown");
    assert!(
        h.app().start_state.timer.is_none(),
        "an idle page has no repeating timer"
    );
    let idle_messages = h.app().handled_messages;
    h.run_timers_after(Duration::from_millis(1000));
    settle(&mut h);
    assert!(
        h.app().start_state.timer.is_none(),
        "an idle visible Start page has no timer"
    );
    assert_eq!(
        h.app().handled_messages,
        idle_messages,
        "an idle visible Start page sends no messages or redraw work"
    );
    assert_eq!(h.app().start_refresh_count, start_count);

    // A project change while visible refreshes once on the next tick; idle ticks do nothing.
    let project = h.app().open.as_ref().expect("project").project.clone();
    let command =
        eostudio_core::edit::create_record_command(&project, "items").expect("create item command");
    h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
        command,
        coalesce: false,
    }));
    settle(&mut h);
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    let after_change = h.app().start_refresh_count;
    assert_eq!(
        after_change,
        start_count + 1,
        "one refresh per data change while visible"
    );
    h.run_timers_after(Duration::from_millis(900));
    settle(&mut h);
    assert_eq!(
        h.app().start_refresh_count,
        after_change,
        "idle ticks do no refresh work"
    );

    // Open the Start page explicitly so it stays as a background tab, then open a document.
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    settle(&mut h);
    assert!(
        h.app().start_page.is_some(),
        "an explicit Start page stays in the background"
    );
    let hidden_count = h.app().start_refresh_count;
    let dock = h.app().dock;
    assert_ne!(
        h.ui()[dock].active_document_id(),
        Some(crate::shell::welcome::EMPTY_WORKSPACE_ID)
    );
    // Project changes and timer intervals while hidden cost no refresh.
    for _ in 0..5 {
        let project = h.app().open.as_ref().expect("project").project.clone();
        let command = eostudio_core::edit::create_record_command(&project, "items")
            .expect("create item command");
        h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
            command,
            coalesce: false,
        }));
        h.send(Msg::Start(StartMsg::Tick));
        h.run_timers_after(Duration::from_millis(300));
        settle(&mut h);
    }
    assert_eq!(
        h.app().start_refresh_count,
        hidden_count,
        "hidden Start page does no work"
    );

    // Shown again: immediate refresh, then a data change refreshes once more.
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    assert_eq!(
        h.app().start_refresh_count,
        hidden_count + 1,
        "showing the Start page refreshes it once"
    );
    assert!(h.app().start_state.timer.is_none());
    // Simulate a change inside the current refresh interval without depending on how long
    // the machine takes to deliver the messages.
    h.send(Msg::Start(crate::msg::StartMsg::PinRefreshForTest));
    settle(&mut h);
    let project = h.app().open.as_ref().expect("project").project.clone();
    let command =
        eostudio_core::edit::create_record_command(&project, "items").expect("create item command");
    h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
        command,
        coalesce: false,
    }));
    settle(&mut h);
    assert!(
        h.app().start_state.timer.is_some(),
        "a change within 250 ms schedules one single-shot timer"
    );
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    assert!(
        h.app().start_state.timer.is_none(),
        "the delayed timer fires once and is cleared"
    );
    assert_eq!(h.app().start_refresh_count, hidden_count + 2);
    // Several rapid changes in one interval still refresh at most once per interval.
    h.send(Msg::Start(crate::msg::StartMsg::PinRefreshForTest));
    settle(&mut h);
    for _ in 0..8 {
        let project = h.app().open.as_ref().expect("project").project.clone();
        let command = eostudio_core::edit::create_record_command(&project, "items")
            .expect("create item command");
        h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
            command,
            coalesce: false,
        }));
    }
    settle(&mut h);
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    assert_eq!(
        h.app().start_refresh_count,
        hidden_count + 3,
        "rapid changes collapse into one refresh per interval"
    );
}

#[test]
fn start_page_fingerprint_cost_stays_small_with_many_problems_and_git_entries() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-fingerprint-cost");
    let problems: Vec<Problem> = (0..5000)
        .map(|index| Problem {
            severity: Severity::Warning,
            code: "test-problem",
            location: Location::File {
                path: format!("test/{index}.toml"),
            },
            message: format!("Problem {index}"),
        })
        .collect();
    let token = h.app().problem_state.generation;
    h.send(Msg::Problems(ProblemsMsg::FullReady {
        token,
        problems,
        linkable_numbers: 0,
        validate_ms: 1,
        announce: false,
    }));
    settle(&mut h);
    let status: Vec<eostudio_git::FileStatus> = (0..2000)
        .map(|index| eostudio_git::FileStatus {
            path: format!("items/item_{index}.toml"),
            staged: None,
            unstaged: Some(eostudio_git::StatusKind::Modified),
            untracked: false,
            conflicted: false,
            conflict_kind: None,
            binary: false,
        })
        .collect();
    let snapshot = crate::shell::git_panel::GitSnapshot {
        status,
        branches: eostudio_git::BranchList {
            current: Some("main".to_owned()),
            branches: Vec::new(),
        },
        remotes: Vec::new(),
        operation: eostudio_git::RepoOperation::None,
    };
    let token = h.app().git.refresh_token;
    h.send(Msg::Git(crate::msg::GitMsg::StatusReady {
        token,
        result: Ok(snapshot),
    }));
    settle(&mut h);
    assert_eq!(h.app().problem_state.all().len(), 5000);
    assert_eq!(h.app().git.status.len(), 2000);

    let rounds = 1000;
    let start = Instant::now();
    let mut checksum = 0u64;
    for _ in 0..rounds {
        checksum ^= crate::shell::start::fingerprint(std::hint::black_box(h.app()));
    }
    let average_ms = start.elapsed().as_secs_f64() * 1000.0 / rounds as f64;
    std::hint::black_box(checksum);
    eprintln!("fingerprint average with 5,000 problems and 2,000 Git entries: {average_ms:.4} ms");
    assert!(
        average_ms < 0.05,
        "fingerprint must use counters only, average {average_ms:.4} ms"
    );
}

#[test]
fn start_page_refreshes_when_problem_text_changes_with_the_same_count() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-problem-text-refresh");
    h.run_timers_after(Duration::from_millis(400));
    settle(&mut h);
    let problems = |message: &str| {
        vec![Problem {
            severity: Severity::Error,
            code: "test-problem",
            location: Location::File {
                path: "test.toml".to_owned(),
            },
            message: message.to_owned(),
        }]
    };
    let token = h.app().problem_state.generation;
    h.send(Msg::Problems(ProblemsMsg::FullReady {
        token,
        problems: problems("first text"),
        linkable_numbers: 0,
        validate_ms: 1,
        announce: false,
    }));
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    let refreshes = h.app().start_refresh_count;
    assert_eq!(
        h.app().problem_state.all().len(),
        1,
        "one problem before the text change"
    );
    assert_eq!(
        h.app()
            .start_state
            .model
            .problem_rows
            .first()
            .map(|row| row.message.as_str()),
        Some("First text")
    );

    let token = h.app().problem_state.generation;
    h.send(Msg::Problems(ProblemsMsg::FullReady {
        token,
        problems: problems("second text"),
        linkable_numbers: 0,
        validate_ms: 1,
        announce: false,
    }));
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    assert_eq!(
        h.app().problem_state.all().len(),
        1,
        "the problem count is unchanged"
    );
    assert_eq!(
        h.app().start_refresh_count,
        refreshes + 1,
        "changing one problem's text refreshes the Start page"
    );
    assert_eq!(
        h.app()
            .start_state
            .model
            .problem_rows
            .first()
            .map(|row| row.message.as_str()),
        Some("Second text")
    );
}

#[test]
fn start_page_refreshes_when_a_git_entry_moves_from_unstaged_to_staged() {
    let (mut h, _temp, _hooks, _dir) = open_empty_project("r5-start-git-state-refresh");
    h.run_timers_after(Duration::from_millis(400));
    settle(&mut h);
    let snapshot = |staged: bool| crate::shell::git_panel::GitSnapshot {
        status: vec![eostudio_git::FileStatus {
            path: "items/wooden_shield.toml".to_owned(),
            staged: staged.then_some(eostudio_git::StatusKind::Modified),
            unstaged: (!staged).then_some(eostudio_git::StatusKind::Modified),
            untracked: false,
            conflicted: false,
            conflict_kind: None,
            binary: false,
        }],
        branches: eostudio_git::BranchList {
            current: Some("main".to_owned()),
            branches: Vec::new(),
        },
        remotes: Vec::new(),
        operation: eostudio_git::RepoOperation::None,
    };
    let token = h.app().git.refresh_token;
    h.send(Msg::Git(crate::msg::GitMsg::StatusReady {
        token,
        result: Ok(snapshot(false)),
    }));
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    let refreshes = h.app().start_refresh_count;
    let before = crate::shell::start::fingerprint(h.app());
    assert_eq!(
        h.app().git.status[0].unstaged,
        Some(eostudio_git::StatusKind::Modified)
    );

    h.send(Msg::Git(crate::msg::GitMsg::StatusReady {
        token,
        result: Ok(snapshot(true)),
    }));
    h.run_timers_after(Duration::from_millis(300));
    settle(&mut h);
    assert_ne!(
        crate::shell::start::fingerprint(h.app()),
        before,
        "moving an entry from unstaged to staged changes the fingerprint"
    );
    assert_eq!(
        h.app().start_refresh_count,
        refreshes + 1,
        "the staged change refreshes the Start page"
    );
}

#[test]
fn start_page_setting_off_and_view_command_reopens_it() {
    let temp = TempDir::new("r5-start-setting-off");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Quiet Project").expect("preset");
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let settings = Settings {
        reopen_last_project: false,
        show_start_page_on_open: false,
        ..Default::default()
    };
    write_settings(&config, &settings);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    wait_open(&mut h);
    assert!(h.app().start_page.is_none(), "setting off skips Start page");
    assert!(h.app().empty_panel.is_none());

    // View > Start Page always opens it, and it stays while documents open.
    let form = h.app().form;
    assert!(
        h.ui()
            .menu_mut(form)
            .expect("menu")
            .items()
            .iter()
            .any(|item| item.caption() == "&View")
    );
    h.send(Msg::Menu(MenuMsg::ShowStartPage));
    settle(&mut h);
    assert!(h.app().start_page.is_some());
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(crate::shell::welcome::EMPTY_WORKSPACE_ID)
    );
    let page = h.app().start_page.clone().expect("start page");
    h.click_widget(page.quick_buttons[0]);
    settle(&mut h);
    assert!(!h.app().documents.is_empty());
    assert!(
        h.app().start_page.is_some(),
        "explicit Start page stays open with documents"
    );

    // Options has the setting checkbox and persists it.
    h.send(Msg::Menu(MenuMsg::Options));
    settle(&mut h);
    let mut checkbox = None;
    for handle in h.widgets::<bevel::CheckBox<Msg>>() {
        if h.ui()[handle].caption() == "Show Start page when a project opens" {
            checkbox = Some(handle);
            break;
        }
    }
    let checkbox = checkbox.expect("Options checkbox");
    assert!(!h.ui()[checkbox].is_checked());
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::SettingsShowStartPage(true),
    ));
    h.send(Msg::Work(
        crate::dialogs::messages::WorkMsg::SettingsResult(bevel::ModalResult::Ok),
    ));
    settle(&mut h);
    assert!(Settings::load().show_start_page_on_open);
}

#[test]
fn welcome_page_1920_is_centered_top_aligned_and_content_sized() {
    let temp = TempDir::new("r5-start-welcome-layout");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let mut settings = Settings {
        reopen_last_project: false,
        ..Default::default()
    };
    for index in 0..10 {
        let dir = temp.path.join(format!("recent_project_{index}"));
        fs::create_dir_all(&dir).expect("recent project dir");
        settings.add_recent(&dir.to_string_lossy());
    }
    assert_eq!(settings.recent_projects.len(), 10);
    write_settings(&config, &settings);
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1920, 1080).expect("GPU adapter");
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1920, 1080)
    };
    settle(&mut h);
    let layout = h.app().welcome_layout.clone().expect("welcome layout");
    let start = h.widget_rect(layout.panel_start).expect("start panel");
    let recent = h.widget_rect(layout.panel_recent).expect("recent panel");
    let shortcuts = h
        .widget_rect(layout.panel_shortcuts)
        .expect("shortcuts panel");
    assert_eq!(start.y, recent.y, "wide panels are top aligned");
    assert_eq!(recent.y, shortcuts.y, "wide panels are top aligned");
    assert!(
        recent.height > 220,
        "Recent Projects shows all 10 rows: {}",
        recent.height
    );
    assert!(
        recent.height < 460,
        "Recent Projects is content-sized, not stretched: {}",
        recent.height
    );
    assert!(
        start.height < 300,
        "Start panel is content-sized: {}",
        start.height
    );
    assert!(
        shortcuts.height < 220,
        "Shortcuts is content-sized: {}",
        shortcuts.height
    );
    let block_right = shortcuts.x + shortcuts.width;
    let block_width = block_right - start.x;
    assert!(
        block_width <= 1202,
        "the whole welcome block is at most about 1200 px wide: {block_width}"
    );
    assert!(
        start.x > 250,
        "the 1920 welcome block is centered with side margins: {}",
        start.x
    );
}

#[test]
fn welcome_page_lists_recent_projects_with_folder_and_date() {
    let temp = TempDir::new("r5-start-welcome-date");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("harbor_world");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Harbor World").expect("preset");
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let mut settings = Settings {
        reopen_last_project: false,
        ..Default::default()
    };
    settings.add_recent(&project_dir.to_string_lossy());
    let date = bevel::Date::new(2026, 12, 28).short();
    let key = Settings::recent_key(&project_dir.to_string_lossy());
    settings.recent_project_dates.insert(key, date.clone());
    write_settings(&config, &settings);
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    settle(&mut h);
    assert!(h.app().welcome_panel.is_some());
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h.widgets();
    let link = links
        .into_iter()
        .find(|handle| h.ui()[*handle].caption().contains("Harbor World"))
        .expect("recent project link");
    let caption = h.ui()[link].caption().to_owned();
    assert!(caption.contains("Harbor World"), "name shown: {caption}");
    assert!(caption.contains("harbor_world"), "folder shown: {caption}");
    let date_shown = h
        .widgets::<Label>()
        .into_iter()
        .any(|label| h.ui()[label].is_visible() && h.ui()[label].caption() == date);
    assert!(date_shown, "date shown next to the recent project");
    assert!(
        !h.widgets::<Label>()
            .into_iter()
            .any(|label| h.ui()[label].is_visible() && h.ui()[label].caption() == "Start"),
        "the welcome page has one title, not a Start caption over EO Studio"
    );
    let mut buttons = Vec::new();
    for button in h.widgets::<Button<Msg>>() {
        if h.ui()[button].is_visible() {
            buttons.push(h.ui()[button].caption().replace('&', ""));
        }
    }
    for expected in [
        "New Project\u{2026}",
        "Open Project\u{2026}",
        "Import\u{2026}",
    ] {
        assert!(buttons.iter().any(|caption| caption == expected));
    }
}

fn seeded_full_project_settings(config: &Path, project_dir: &Path, project: &Project) {
    let item_key = m47_v1_sorted_keys(project, "items")
        .into_iter()
        .next()
        .expect("item");
    let npc_key = m47_v1_sorted_keys(project, "npcs")
        .into_iter()
        .next()
        .expect("npc");
    let map_key = project.map_documents.keys().next().cloned().expect("map");
    let docs = [
        DocKey::Record {
            table: "items".to_owned(),
            key: item_key,
        },
        DocKey::Map(map_key),
        DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_key,
        },
    ];
    let project_key = Settings::project_key(project_dir);
    let mut settings = Settings {
        reopen_last_project: false,
        ..Default::default()
    };
    settings.add_recent(&project_dir.to_string_lossy());
    settings.project_recent_documents.insert(
        project_key,
        docs.iter()
            .map(crate::documents::encode_document_key)
            .collect(),
    );
    write_settings(config, &settings);
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_config_path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "EO Studio")
        .env("GIT_AUTHOR_EMAIL", "studio@example.test")
        .env("GIT_COMMITTER_NAME", "EO Studio")
        .env("GIT_COMMITTER_EMAIL", "studio@example.test")
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

/// Creates a small repository with one tracked file and one untracked file.
fn init_git_with_changes(dir: &Path) {
    run_git(dir, &["init", "-q"]);
    run_git(dir, &["branch", "-M", "main"]);
    fs::write(
        dir.join(".git/info/exclude"),
        "*\n!tracked.txt\n!new_file.txt\n",
    )
    .expect("write exclude");
    fs::write(dir.join("tracked.txt"), "first\n").expect("write tracked");
    run_git(dir, &["add", "tracked.txt"]);
    run_git(dir, &["commit", "-q", "-m", "First commit"]);
    fs::write(dir.join("tracked.txt"), "second\n").expect("modify tracked");
    fs::write(dir.join("new_file.txt"), "new\n").expect("write untracked");
}

#[test]
#[ignore = "r5 start page review screenshots (writes PNGs to target/review; run with --ignored)"]
fn r5_start_pictures() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r5_start_pictures: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r5_start_pictures: client test data is missing");
        return;
    };
    for (size, width, height) in [("1024", 1024u32, 768u32), ("1920", 1920u32, 1080u32)] {
        for (font_suffix, large) in [("", false), ("-large", true)] {
            // Full project with recent documents, problems, Git status and build targets.
            {
                let temp = TempDir::new(&format!("r5-start-pic-full-{size}{font_suffix}"));
                let config = temp.path.join("config");
                let project_dir = temp.path.join("project");
                fs::create_dir_all(&config).expect("config dir");
                let project = import_test_project_with_client(&server, &client_dir, &project_dir);
                seeded_full_project_settings(&config, &project_dir, &project);
                init_git_with_changes(&project_dir);
                let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
                let mut h = Harness::<App>::new(width, height).expect("GPU adapter");
                if large {
                    h.ui().set_font(large_font());
                }
                wait_open(&mut h);
                let deadline = Instant::now() + Duration::from_secs(20);
                while h.app().git.status.is_empty()
                    && h.app().git.status_task.is_some()
                    && Instant::now() < deadline
                {
                    let _ = h.wait_for_message(Duration::from_millis(50));
                }
                let form = h.app().form;
                {
                    let __r = h.ui().form_rect(form).unwrap_or_default();
                    h.ui()
                        .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
                };
                settle(&mut h);
                h.send(Msg::Start(StartMsg::Tick));
                settle(&mut h);
                save_app_screenshot(&mut h, &format!("r5-start-full-{size}{font_suffix}.png"));
            }
            // New empty project.
            {
                let temp = TempDir::new(&format!("r5-start-pic-empty-{size}{font_suffix}"));
                let config = temp.path.join("config");
                let project_dir = temp.path.join("empty_project");
                fs::create_dir_all(&config).expect("config dir");
                let mut project = Project::from_preset("0.3.x", "New Project").expect("preset");
                project
                    .save(&NativeFs, &project_dir.to_string_lossy())
                    .expect("save project");
                let _hooks = TestHooks::set(Some(config), Some(project_dir));
                let mut h = Harness::<App>::new(width, height).expect("GPU adapter");
                if large {
                    h.ui().set_font(large_font());
                }
                wait_open(&mut h);
                let form = h.app().form;
                {
                    let __r = h.ui().form_rect(form).unwrap_or_default();
                    h.ui()
                        .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
                };
                settle(&mut h);
                save_app_screenshot(&mut h, &format!("r5-start-empty-{size}{font_suffix}.png"));
            }
            // Welcome with no recent projects.
            {
                let temp = TempDir::new(&format!("r5-start-pic-none-{size}{font_suffix}"));
                let config = temp.path.join("config");
                fs::create_dir_all(&config).expect("config dir");
                let _hooks = TestHooks::set(Some(config), None);
                let mut h = Harness::<App>::new(width, height).expect("GPU adapter");
                if large {
                    h.ui().set_font(large_font());
                }
                let form = h.app().form;
                {
                    let __r = h.ui().form_rect(form).unwrap_or_default();
                    h.ui()
                        .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
                };
                settle(&mut h);
                save_app_screenshot(
                    &mut h,
                    &format!("r5-start-welcome-empty-{size}{font_suffix}.png"),
                );
            }
            // Welcome with recent projects (folder and date).
            {
                let temp = TempDir::new(&format!("r5-start-pic-recent-{size}{font_suffix}"));
                let config = temp.path.join("config");
                fs::create_dir_all(&config).expect("config dir");
                let mut settings = Settings {
                    reopen_last_project: false,
                    ..Default::default()
                };
                for (index, name) in ["Harbor World", "Amber Isles", "Night Market"]
                    .iter()
                    .enumerate()
                {
                    let dir = temp.path.join(format!("project_{index}"));
                    let mut project = Project::from_preset("0.3.x", name).expect("preset");
                    project
                        .save(&NativeFs, &dir.to_string_lossy())
                        .expect("save project");
                    settings.add_recent(&dir.to_string_lossy());
                    let key = Settings::recent_key(&dir.to_string_lossy());
                    settings
                        .recent_project_dates
                        .insert(key, bevel::Date::new(2026, 12, 28 - index as i32).short());
                }
                write_settings(&config, &settings);
                let _hooks = TestHooks::set(Some(config), None);
                let mut h = Harness::<App>::new(width, height).expect("GPU adapter");
                if large {
                    h.ui().set_font(large_font());
                }
                let form = h.app().form;
                {
                    let __r = h.ui().form_rect(form).unwrap_or_default();
                    h.ui()
                        .set_form_bounds(form, __r.x, __r.y, width as i32, height as i32)
                };
                settle(&mut h);
                save_app_screenshot(
                    &mut h,
                    &format!("r5-start-welcome-recent-{size}{font_suffix}.png"),
                );
            }
        }
    }
}
