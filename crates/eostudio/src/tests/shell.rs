use super::harness::*;

/// Writes a per-user settings file with `recent` projects through the TOML
/// serializer, so Windows backslashes in paths are escaped correctly.
fn seed_recent_settings(config: &Path, recent: &[String]) {
    let settings = Settings {
        recent_projects: recent.to_vec(),
        reopen_last_project: false,
        ..Settings::default()
    };
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("serialize settings"),
    )
    .expect("seed settings");
}

#[test]
fn opens_imported_project_lists_problems_and_opens_document() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping opens_imported_project_lists_problems_and_opens_document: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    real_import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );

    let form = h.app().form;
    let caption = h
        .ui()
        .form_caption(form)
        .expect("the main form has a caption")
        .to_owned();
    assert_eq!(caption, "EO Studio \u{2014} A1 Test Project");

    let (expected_len, load_ms, doc) = {
        let app = h.app();
        let open = app.open.as_ref().expect("project should be open");
        assert_eq!(open.project.manifest.name, "A1 Test Project");
        let refs = RefIndex::build(&open.project);
        let expected = validate::validate(&open.project, &refs);
        assert_eq!(open.problems, expected, "stored problems match validate()");
        assert_eq!(
            app.output_lines
                .iter()
                .filter(|line| line.starts_with("Loaded project in "))
                .count(),
            1,
            "the Output pane logs the load time"
        );
        let (table, key, name) = first_record_with_name(&open.project);
        let doc_key = DocKey::Record { table, key };
        assert_eq!(
            document_title(Some(&open.project), &doc_key),
            name,
            "the document title is the record's name"
        );
        (expected.len(), open.load_ms, doc_key)
    };

    let problems_list = h.app().problems_list;
    let list_len = h.ui()[problems_list].len();
    let columns: Vec<String> = h.ui()[problems_list]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    assert_eq!(columns, ["Severity", "Category", "Location", "Message"]);
    let grouped_total: usize = h.app().problem_state.view.iter().map(|row| row.count).sum();
    assert_eq!(
        grouped_total, expected_len,
        "Problems groups duplicate findings without losing any"
    );
    assert!(list_len <= expected_len, "grouping collapses repeated rows");

    let status = h.app().status;
    let expected_status = format!("Loaded project in {load_ms} ms");
    assert_eq!(h.ui()[status].text(0), Some(expected_status.as_str()));
    assert_eq!(
        h.ui()[status].text(crate::shell::status::PROJECT),
        Some("A1 Test Project")
    );

    eprintln!(
        "project open took {load_ms} ms ({} build)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );

    // Open a placeholder document through the public message path and check the tab.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let (panel, dock, doc_id, title) = {
        let app = h.app();
        assert_eq!(app.documents.len(), 1);
        let document = &app.documents[0];
        assert!(document.open);
        assert_eq!(document.key, doc);
        (
            document.panel,
            app.dock,
            doc.panel_id(),
            document_title(app.open.as_ref().map(|open| open.project.as_ref()), &doc),
        )
    };
    assert_eq!(h.ui()[panel].title(), title);
    let order: Vec<String> = h.ui()[dock]
        .document_order()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(order, vec![doc_id.clone()]);
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));

    // Window → Close All Documents destroys the panel; reopening builds it fresh.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    assert!(
        h.app().documents.is_empty(),
        "closed documents are removed, not hidden"
    );
    assert_eq!(
        h.ui()[dock].document_order(),
        vec![crate::shell::welcome::EMPTY_WORKSPACE_ID],
        "the calm empty-workspace placeholder replaces the closed tabs"
    );
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    assert_eq!(h.app().documents.len(), 1);
    assert!(h.app().documents[0].open);
    assert_eq!(h.ui()[dock].document_order(), vec![doc_id.as_str()]);

    // View toggles a panel and persists the layout; Reset Layout restores the default and
    // clears the saved custom layout.
    let output_id = crate::shell::dock::OUTPUT_ID;
    let output_panel = h.app().output_panel;
    h.send(Msg::View(crate::msg::ViewMsg::TogglePanel(
        crate::msg::PanelKind::Output,
    )));
    assert_eq!(
        h.ui()[dock].is_panel_active(output_id),
        Some(true),
        "reaching a hidden panel brings it to the front"
    );
    assert_eq!(h.ui()[dock].is_panel_closed(output_id), Some(false));
    h.send(Msg::View(crate::msg::ViewMsg::TogglePanel(
        crate::msg::PanelKind::Output,
    )));
    assert_eq!(h.ui()[dock].is_panel_closed(output_id), Some(true));
    assert!(h.app().settings.dock_layout.is_some());
    h.send(Msg::View(crate::msg::ViewMsg::ResetLayout));
    assert_eq!(h.ui()[dock].is_panel_closed(output_id), Some(false));
    assert!(h.app().settings.dock_layout.is_none());
    // Reset keeps the open tool panels usable and the project open.
    assert!(h.app().open.is_some());
    assert_eq!(h.app().output_panel, output_panel);
}

#[test]
fn project_tree_expands_filters_and_opens_record() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping project_tree_expands_filters_and_opens_record: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping project_tree_expands_filters_and_opens_record: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("tree");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_tree_test_project(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "project load timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }

    // The top-level sections are in the fixed order.
    let tree = h.app().project_tree;
    let roots = h.ui()[tree].roots().to_vec();
    let root_keys: Vec<String> = roots
        .iter()
        .map(|node| h.ui()[tree].key(*node).expect("root key").to_owned())
        .collect();
    assert_eq!(
        root_keys,
        [
            "table:interface",
            "table:items",
            "table:npcs",
            "table:spells",
            "table:classes",
            "table:shops",
            "table:inns",
            "table:skill_masters",
            "table:maps",
            "table:quests",
            "table:graphics",
            "table:strings",
            "table:help",
            "table:schemas",
            "formulas",
        ]
    );
    let root_captions: Vec<String> = roots
        .iter()
        .map(|node| {
            h.ui()[tree]
                .caption(*node)
                .expect("root caption")
                .to_owned()
        })
        .collect();
    let item_count = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .tables
        .get("items")
        .unwrap()
        .len();
    let items_root_index = root_keys
        .iter()
        .position(|key| key == "table:items")
        .unwrap();
    assert_eq!(root_captions[0], "Interface (6)");
    assert_eq!(
        root_captions[items_root_index],
        format!("Items ({item_count})")
    );
    let gfx_root_index = root_keys
        .iter()
        .position(|key| key == "table:graphics")
        .unwrap();
    assert_eq!(root_captions[gfx_root_index], "Graphics (26)");

    // Expand Items with the keyboard (Right on the selected root). Children are
    // created lazily on that first expand.
    let items_node = h.ui()[tree].find("table:items").expect("Items root");
    assert!(h.ui()[tree].children(items_node).is_none());
    h.focus_widget(tree);
    h.ui()[tree].select(Some(items_node));
    h.press_key(BevelKey::Right, Modifiers::NONE);

    let tree = h.app().project_tree;
    let items_node = h.ui()[tree].find("table:items").expect("Items root");
    let children = h.ui()[tree]
        .children(items_node)
        .expect("Items children loaded")
        .to_vec();
    let expected = first_item_rows(&h.app().open.as_ref().unwrap().project, 5);
    let expected_captions: Vec<&str> = expected.iter().map(|(name, _)| name.as_str()).collect();
    let got: Vec<(String, String)> = children
        .iter()
        .take(5)
        .map(|node| {
            (
                h.ui()[tree].caption(*node).expect("row caption").to_owned(),
                h.ui()[tree].detail(*node).unwrap_or("").to_owned(),
            )
        })
        .collect();
    let got_captions: Vec<&str> = got.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(got_captions, expected_captions);
    assert_eq!(got[0].0, "Gold");
    assert_eq!(got[1].0, "small Health Potion");
    assert_eq!(got[2].0, "small Mana Potion");
    assert!(
        got.iter().all(|(_, detail)| detail.is_empty()),
        "tree rows never show raw #id details: {got:?}"
    );
    // The id stays available in the tooltip.
    let gold_tip = h
        .app()
        .tree
        .tooltip_for_node(children[0])
        .expect("item tooltip");
    assert!(
        gold_tip
            .lines()
            .iter()
            .any(|line| line.starts_with("ID: 1")),
        "tooltip keeps the locked id: {gold_tip:?}"
    );

    // Select a row that still has its generic icon when one exists, so we can prove the
    // later swap keeps the expansion and selection without rebuilding the tree. Fast
    // parallel builds can deliver all of the requested thumbnails while the expand key
    // event settles; in that case the row icon is already the loaded thumbnail.
    let pending_row = children
        .iter()
        .copied()
        .find(|&node| h.ui()[tree].node_image(node) == Some(0));
    let swap_row = pending_row.unwrap_or(children[0]);
    let generic_icon = h.ui()[tree].node_image(swap_row).expect("row icon");
    if pending_row.is_some() {
        assert_eq!(generic_icon, 0, "generic table icon index");
    }
    h.ui()[tree].select(Some(swap_row));

    // Wait for every requested item thumbnail; icons swap in place in the existing tree.
    let thumb_deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().tree.pending_count() > 0 {
        assert!(
            std::time::Instant::now() < thumb_deadline,
            "timed out waiting for ThumbReady messages"
        );
        let _ = h.wait_for_message(Duration::from_millis(200));
    }
    assert!(
        h.app().tree.loaded_icon_count() > 0,
        "arrived thumbnails should be in the tree's image list"
    );
    let tree = h.app().project_tree;
    let items_node = h.ui()[tree].find("table:items").expect("Items root");
    assert!(h.ui()[tree].is_expanded(items_node));
    assert_eq!(
        h.ui()[tree].selection(),
        Some(swap_row),
        "selection survives thumbnail swaps"
    );
    let thumb_icon = h.ui()[tree].node_image(swap_row).expect("swapped row icon");
    assert_ne!(thumb_icon, 0, "the row icon is not the generic table icon");
    if pending_row.is_some() {
        assert_ne!(
            thumb_icon, generic_icon,
            "the row icon swapped to its thumbnail"
        );
    }
    let first_row_caption = h.ui()[tree]
        .children(items_node)
        .and_then(|children| children.first().copied())
        .and_then(|node| h.ui()[tree].caption(node).map(str::to_owned));
    assert_eq!(first_row_caption.as_deref(), Some("Gold"));
    let first_row_detail = h.ui()[tree]
        .children(items_node)
        .and_then(|children| children.first().copied())
        .and_then(|node| h.ui()[tree].detail(node).map(str::to_owned));
    assert_eq!(first_row_detail.as_deref(), Some(""));

    let snapshot = review_dir().join("a8-tree.png");
    h.render()
        .save_png(&snapshot)
        .expect("save the expanded project tree snapshot");

    // Typing in the filter box filters rows across all tables, case-insensitively
    // over name, key and id, and expands tables with matches.
    let filter = h.app().tree.filter_edit();
    h.focus_widget(filter);
    let query = "wooden";
    let mut timings = Vec::new();
    for ch in query.chars() {
        h.press_key(BevelKey::Char(ch), Modifiers::NONE);
        timings.push(h.app().tree.last_filter_us());
    }
    eprintln!(
        "project filter timings for {query:?} (debug={}): {:?} us per keystroke",
        cfg!(debug_assertions),
        timings
    );
    let tree = h.app().project_tree;
    let visible = h.ui()[tree].visible_nodes();
    let visible_keys: Vec<String> = visible
        .iter()
        .map(|node| h.ui()[tree].key(*node).expect("node key").to_owned())
        .collect();
    assert_eq!(
        visible_keys,
        [
            "table:items",
            "record:items:wooden_protector",
            "record:items:wooden_protector_2",
        ]
    );
    let visible_captions: Vec<String> = visible
        .iter()
        .map(|node| {
            h.ui()[tree]
                .caption(*node)
                .expect("node caption")
                .to_owned()
        })
        .collect();
    assert_eq!(
        visible_captions,
        [
            format!("Items ({item_count})"),
            "Wooden Protector".to_owned(),
            "Wooden Protector".to_owned(),
        ]
    );
    let visible_details: Vec<String> = visible
        .iter()
        .skip(1)
        .map(|node| h.ui()[tree].detail(*node).unwrap_or("").to_owned())
        .collect();
    assert_eq!(visible_details.len(), 2);
    assert!(
        visible_details.iter().all(|detail| !detail.is_empty()
            && !detail.contains("wooden")
            && !detail.contains("protector")),
        "duplicate rows show schema words, never raw keys: {visible_details:?}"
    );
    assert_ne!(
        visible_details[0], visible_details[1],
        "duplicate display names show what differs in the schema: {visible_details:?}"
    );

    // A broad one-letter query is the worst case; time it too, then Esc clears.
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    assert_eq!(h.app().tree.filter_text(), "");
    assert_eq!(h.ui()[filter].text(), "");
    h.send(Msg::Tree(TreeMsg::FilterChanged("a".to_owned())));
    eprintln!(
        "project filter broad query \"a\" (debug={}): {} us",
        cfg!(debug_assertions),
        h.app().tree.last_filter_us()
    );
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    assert_eq!(h.app().tree.filter_text(), "");
    let tree = h.app().project_tree;
    let visible = h.ui()[tree].visible_nodes();
    assert!(
        visible.len() > 100,
        "clearing the filter restores the expanded Items children"
    );

    // Enter on a selected row opens its placeholder document tab.
    let row = h.ui()[tree]
        .find("record:items:wooden_protector")
        .expect("selected item row");
    h.ui()[tree].select(Some(row));
    h.focus_widget(tree);
    h.press_key(BevelKey::Enter, Modifiers::NONE);
    let expected_doc = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("wooden_protector").expect("key"),
    };
    assert_eq!(h.app().documents.len(), 1);
    let document = &h.app().documents[0];
    assert!(document.open);
    assert_eq!(document.key, expected_doc);
    let dock = h.app().dock;
    let expected_id = expected_doc.panel_id();
    let order: Vec<String> = h.ui()[dock]
        .document_order()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert_eq!(order, vec![expected_id.clone()]);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(expected_id.as_str())
    );

    // Copy Key puts the record key on the clipboard.
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::CopyKey,
        node_key: "record:items:wooden_protector".to_owned(),
    }));
    assert_eq!(h.clipboard(), "wooden_protector");
}

#[test]
fn recent_projects_are_capped_and_persist() {
    let temp = TempDir::new("settings");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config");
    let _hooks = TestHooks::set(Some(config), None);

    let mut settings = Settings::default();
    for index in 0..10 {
        settings.add_recent(&format!("/projects/project-{index}"));
    }
    assert_eq!(settings.recent_projects.len(), RECENT_LIMIT);
    assert_eq!(settings.recent_projects[0], "/projects/project-9");
    assert_eq!(settings.recent_projects[7], "/projects/project-2");

    settings.add_recent("/projects/project-5");
    assert_eq!(settings.recent_projects.len(), RECENT_LIMIT);
    assert_eq!(settings.recent_projects[0], "/projects/project-5");
    assert_eq!(
        settings
            .recent_projects
            .iter()
            .filter(|entry| *entry == "/projects/project-5")
            .count(),
        1
    );

    settings.dock_layout = Some("(panels: [])".to_owned());
    settings.map_view.show_iso_grid = true;
    settings.map_view.show_specs = true;
    settings.map_view.layers = vec![true; 9];
    settings.map_view.layers[3] = false;
    settings.map_view.show_npcs = false;
    settings.save().expect("save settings");
    let loaded = Settings::load();
    assert_eq!(loaded, settings);
    assert!(loaded.map_view.show_iso_grid);
    assert!(loaded.map_view.show_specs);
    assert!(!loaded.map_view.layers[3]);
    assert!(!loaded.map_view.show_npcs);
}

#[test]
fn problems_incremental_edits_focus_and_goto_picker() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping problems_incremental_edits_focus_and_goto_picker: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping problems_incremental_edits_focus_and_goto_picker: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("a6-problems-goto");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_tree_test_project(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "project load timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }

    // The Problems count equals validate() after load: 22 errors (including a quest
    // unknown-state; quest NPC behaviour ids no longer need to match a quest record),
    // 27 help warnings + 20 quest raw-number warnings + 12 grouped entity-requires
    // warnings (chest items without a Chest spec) + 16 grouped blocked warp landings
    // and 7 info. The 7 info problems are the previous 4 plus three "never drops" drop
    // rows: Rat's gold drop and Yeti's baru and baruta drops have minimum amount 0.
    // (KilledNpcs now converts its NPC record ids, so 14 fewer raw numbers remain.)
    let (expected, validate_us, full_validate_us, names_by_key) = {
        let open = h.app().open.as_ref().expect("project open");
        let refs = RefIndex::build(&open.project);
        let start = Instant::now();
        let expected = validate::validate(&open.project, &refs);
        let full_validate_us = start.elapsed().as_micros();
        let items = open.project.tables.get("items").expect("items table");
        let mut names_by_key: Vec<(Key, String)> = Vec::new();
        if let Some(schema) = open.project.schema("items") {
            let name_field = schema
                .fields
                .iter()
                .find(|field| field.role(&Role::Name))
                .expect("name role");
            for (key, record) in items {
                if let Some(Value::Str(name)) = record.get(&name_field.name) {
                    names_by_key.push((key.clone(), name.clone()));
                }
            }
        }
        (expected, open.validate_ms, full_validate_us, names_by_key)
    };
    eprintln!(
        "full validate on test project ({} build): {} us (load measured {} ms)",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        full_validate_us,
        validate_us
    );
    {
        let app = h.app();
        assert_eq!(
            app.problem_state.all(),
            expected,
            "loaded problems match validate()"
        );
        assert_eq!(app.problems_list, app.problem_state.list);
    }
    let list = h.app().problems_list;
    let grouped_total: usize = h.app().problem_state.view.iter().map(|row| row.count).sum();
    assert_eq!(grouped_total, expected.len());
    assert!(h.ui()[list].len() <= expected.len());
    let columns: Vec<String> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.caption().to_owned())
        .collect();
    assert_eq!(columns, ["Severity", "Category", "Location", "Message"]);
    let counts_with =
        |severity: Severity| expected.iter().filter(|p| p.severity == severity).count();
    assert_eq!(counts_with(Severity::Error), 22);
    assert_eq!(counts_with(Severity::Warning), 75);
    assert_eq!(counts_with(Severity::Info), 7);
    eprintln!(
        "loaded problems: {} total ({} errors, {} warnings, {} info)",
        expected.len(),
        counts_with(Severity::Error),
        counts_with(Severity::Warning),
        counts_with(Severity::Info)
    );

    // The severity filters are real toggle buttons; no "[x]" caption prefixes.
    let (error_button, warning_button, info_button) = {
        let state = &h.app().problem_state;
        (state.error_button, state.warning_button, state.info_button)
    };
    assert_eq!(h.ui()[error_button].caption(), "Errors (22)");
    assert_eq!(h.ui()[warning_button].caption(), "Warnings (75)");
    assert_eq!(h.ui()[info_button].caption(), "Info (7)");
    assert!(h.ui()[error_button].is_checked());
    assert!(h.ui()[warning_button].is_checked());
    assert!(h.ui()[info_button].is_checked());
    // Snapshot the Problems panel with severity icons and pressed filter toggles.
    let scratch = review_dir();
    h.render()
        .save_png(&scratch.join("a8-problems.png"))
        .expect("save Problems snapshot");
    // Clicking a toggle hides that severity; clicking again restores it.
    let total_rows = h.ui()[list].len();
    let info_rows = h
        .app()
        .problem_state
        .view
        .iter()
        .filter(|row| row.problem.severity == Severity::Info)
        .count();
    h.click_widget(info_button);
    assert!(!h.ui()[info_button].is_checked());
    assert_eq!(h.ui()[list].len(), total_rows - info_rows);
    h.click_widget(info_button);
    assert!(h.ui()[info_button].is_checked());
    assert_eq!(h.ui()[list].len(), total_rows);

    // A map problem opens the map document now that A9 replaced the placeholder.
    let map_row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| matches!(entry.problem.location, Location::Map { .. }))
        .expect("a map problem in the imported test project");
    let map_message = h.app().problem_state.view[map_row].message.clone();
    let map_location = h.app().problem_state.view[map_row].problem.location.clone();
    h.send(Msg::Problems(ProblemsMsg::Activate(map_row)));
    let Location::Map {
        key: expected_map, ..
    } = map_location
    else {
        unreachable!()
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == DocKey::Map(expected_map.clone())),
        "activating a map problem opens its map document"
    );
    h.send(Msg::Problems(ProblemsMsg::ContextAction {
        row: map_row,
        action: ProblemAction::CopyMessage,
    }));
    assert_eq!(h.clipboard(), map_message);

    // Find a reference field whose current key resolves to an existing record (so its
    // "Go to" button is enabled and focusable), then set it to a dangling id through the
    // app's normal edit Command path.
    let (target_table, target_key, class_path, old_ref_value) = {
        let open = h.app().open.as_ref().expect("project open");
        let exists = |table: &str, key: &Key| match table {
            "maps" => open.project.map_documents.contains_key(key),
            "quests" => open.project.quests.contains_key(key),
            _ => open
                .project
                .tables
                .get(table)
                .is_some_and(|records| records.contains_key(key)),
        };
        let mut chosen = None;
        for (table, field_name) in [
            ("items", "class_requirement"),
            ("npcs", "behavior_id"),
            ("shops", "class_requirement"),
        ] {
            let Some(records) = open.project.tables.get(table) else {
                continue;
            };
            let path = FieldPath::new(field_name);
            let mut keys: Vec<Key> = records.keys().cloned().collect();
            keys.sort();
            for key in keys {
                let target = RecordRef::new(table, key.clone());
                let Ok(old) = edit::value_at(&open.project, &target, &path) else {
                    continue;
                };
                let Ok(Some(info)) = edit::reference_info(&open.project, &target, &path) else {
                    continue;
                };
                if let (Value::Ref(RefValue::Key(ref_value)), Some(target_table)) =
                    (&info.value, info.table.as_deref())
                    && exists(target_table, ref_value)
                {
                    chosen = Some((table.to_owned(), key, path, old));
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        chosen.expect("a record with a live reference field")
    };
    let target_doc = DocKey::Record {
        table: target_table.clone(),
        key: target_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(target_doc.clone())));
    let (ref_focus, panel_id) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.key == target_doc)
            .expect("target item document");
        let editor = document.editor.as_ref().expect("item editor");
        let focus = match editor.fields.get(&class_path) {
            Some(FieldBinding::Ref { field }) => field.focus,
            other => panic!("class reference binding: {other:?}"),
        };
        (focus, target_doc.panel_id())
    };
    let before_count = h.app().problem_state.all().len();

    let command = Command::SetValue {
        target: RecordRef::new(&target_table, target_key.clone()),
        path: class_path.clone(),
        old: old_ref_value.clone(),
        new: Value::Ref(RefValue::Dangling(12345)),
    };
    h.send(Msg::Command(CommandMsg::Apply {
        doc: target_doc.clone(),
        command,
        coalesce: false,
    }));
    assert_eq!(
        h.app().problem_state.all().len(),
        before_count,
        "validation waits for the debounce timer"
    );
    h.run_timers_after(Duration::from_millis(300));
    let after_edit_count = h.app().problem_state.all().len();
    let incremental_us = h.app().problem_state.last_incremental_us;
    eprintln!(
        "incremental validate per edit ({} build): {} us (problems {} -> {})",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        incremental_us,
        before_count,
        after_edit_count
    );
    let dangling_problem = Problem {
        severity: Severity::Error,
        code: validate::DANGLING_REF,
        location: Location::Record {
            table: target_table.clone(),
            key: target_key.clone(),
            path: class_path.clone(),
        },
        message: String::new(),
    };
    {
        let open = h.app().open.as_ref().expect("project open");
        let refs = RefIndex::build(&open.project);
        let full = validate::validate(&open.project, &refs);
        assert_eq!(
            h.app().problem_state.all(),
            full,
            "incremental result equals full validate()"
        );
        let found = full
            .iter()
            .find(|problem| {
                problem.code == validate::DANGLING_REF
                    && problem.location == dangling_problem.location
            })
            .expect("setting a dangling id adds dangling-ref");
        assert!(found.message.contains("12345"));
        assert!(h.app().problem_state.all().iter().any(|problem| {
            problem.code == validate::DANGLING_REF && problem.location == dangling_problem.location
        }));
    }
    // Status bar counts follow the updated panel.
    let expected_summary = crate::shell::status::problem_summary(h.app().problem_state.all());
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(crate::shell::status::PROBLEMS),
        Some(expected_summary.as_str())
    );

    // Double-click the dangling-ref problem row: it opens the target record document and
    // focuses its Class requirement reference field.
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| {
            entry.problem.code == validate::DANGLING_REF
                && entry.problem.location == dangling_problem.location
        })
        .expect("dangling-ref row in the view");
    h.render();
    h.ui()[list].select(Some(row));
    h.render();
    let rect = h.widget_rect(list).expect("Problems list is visible");
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    let mut click_y = None;
    for dy in 0..rect.height {
        if h.ui()[list].hit_test(Point::new(40, dy), font.as_ref(), &metrics) == Some(row) {
            click_y = Some(dy);
            break;
        }
    }
    let click_y = click_y.expect("dangling-ref row is visible after select");
    h.double_click(Point::new(rect.x + 40, rect.y + click_y));
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].active_document_id(), Some(panel_id.as_str()));
    assert!(
        h.has_focus(ref_focus),
        "double-clicking the problem focuses the broken reference field"
    );

    // Undo restores the reference; after the debounce the dangling-ref problem disappears.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.run_timers_after(Duration::from_millis(300));
    {
        let open = h.app().open.as_ref().expect("project open");
        let refs = RefIndex::build(&open.project);
        let full = validate::validate(&open.project, &refs);
        assert_eq!(h.app().problem_state.all(), full);
        assert!(
            !h.app().problem_state.all().iter().any(|problem| {
                problem.code == validate::DANGLING_REF
                    && problem.location == dangling_problem.location
            }),
            "undo removes the dangling-ref problem"
        );
        let target = RecordRef::new(&target_table, target_key.clone());
        assert_eq!(
            edit::value_at(&open.project, &target, &class_path).unwrap(),
            old_ref_value
        );
    }

    // Go to anything (Ctrl+,): type a known unique item name and press Enter.
    let name_counts: BTreeMap<String, usize> = {
        let mut counts = BTreeMap::new();
        for (_, name) in &names_by_key {
            *counts.entry(name.clone()).or_insert(0) += 1;
        }
        counts
    };
    let unique_item = names_by_key
        .iter()
        .find(|(_, name)| !name.is_empty() && name_counts.get(name) == Some(&1))
        .cloned()
        .expect("a unique item name");
    let (unique_key, unique_name) = unique_item;
    let goto_doc = DocKey::Record {
        table: "items".to_owned(),
        key: unique_key.clone(),
    };
    let entry_count = h.app().search_state.entries.len();
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    assert!(h.app().search_state.open, "Ctrl+, opens Go to anything");
    let pick = h.app().search_state.pick;
    assert!(h.ui()[pick].is_open());
    let mut filter_timings = Vec::new();
    for ch in unique_name.chars() {
        h.type_text(&ch.to_string());
        filter_timings.push(h.app().search_state.last_filter_us);
    }
    eprintln!(
        "go-to filter per keystroke over {entry_count} entries ({} build), query {:?}: {:?} us",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        unique_name,
        filter_timings
    );
    assert_eq!(h.ui()[pick].filter(), unique_name);
    let selected_row = h.ui()[pick].selected().expect("a selected match");
    let selected_entry = h
        .app()
        .search_state
        .entry_at_row(selected_row)
        .expect("the selected picker row is an entry");
    assert_eq!(
        h.app().search_state.entries[selected_entry].doc.as_ref(),
        Some(&goto_doc)
    );
    // Wait for the matched row's thumbnail so the snapshot shows the icon.
    let thumb_deadline = Instant::now() + Duration::from_secs(30);
    while !h.app().search_state.pending_thumbs.is_empty() {
        assert!(
            Instant::now() < thumb_deadline,
            "timed out waiting for the Go to thumbnail"
        );
        let _ = h.wait_for_message(Duration::from_millis(200));
    }
    h.render()
        .save_png(&scratch.join("a6-goto.png"))
        .expect("save Go to snapshot");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open(), "picking closes the picker");
    assert!(!h.app().search_state.open);
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == goto_doc)
        .expect("picked item document opens");
    assert!(document.open);
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(goto_doc.panel_id().as_str())
    );
}

#[test]
fn f5_problem_focus_switches_editor_tab_and_shows_help() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F5 problem focus test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F5 problem focus test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f5-problem-tab");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&project);
    let mut record = project
        .tables
        .get("items")
        .and_then(|items| items.get(&item_key))
        .expect("item record")
        .clone();
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Key(Key::new("missing_class").expect("key"))),
    );
    project.insert_record("items", item_key.clone(), record);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save broken project");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let row = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|entry| {
            matches!(
                &entry.problem.location,
                Location::Record { table, key, path }
                    if table == "items" && *key == item_key && path.as_str() == "class_requirement"
            )
        })
        .expect("missing-ref problem on the item's class_requirement");
    h.send(Msg::Problems(ProblemsMsg::Activate(row)));
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    let _ = h.render();
    let (active, field, title, body) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document opened by the problem");
        let editor = document.editor.as_ref().expect("item editor");
        let field = ref_field_binding(h.app(), &doc, &FieldPath::new("class_requirement"));
        let (title, body) = editor.help_text();
        (editor.active_tab_caption(), field, title, body)
    };
    assert_eq!(active, "General", "problem focus switches tabs");
    assert!(h.has_focus(field.focus), "the problem field takes focus");
    assert_eq!(title, "Class requirement");
    assert!(
        body.contains("Class required") || body.contains("class required"),
        "problem field help: {body}"
    );
}

#[test]
fn closing_dirty_document_prompts_cancel_no_and_yes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping closing_dirty_document_prompts_cancel_no_and_yes: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping closing_dirty_document_prompts_cancel_no_and_yes: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("a8-close");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = npc_with_drops(&initial_project).expect("a test NPC with drops");
    let target = RecordRef::new("npcs", npc_key.clone());
    let name_path = FieldPath::new("name");
    let old_name = match edit::value_at(&initial_project, &target, &name_path).unwrap() {
        Value::Str(name) => name,
        other => panic!("npc name is a string: {other:?}"),
    };
    let new_name = format!("{old_name} edited");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let doc_id = doc.panel_id();
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: name_path.clone(),
        value: new_name.clone(),
        coalesce: false,
    }));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));

    // Cancel keeps the dirty document open.
    h.press_key(InputKey::F(4), Modifiers::CTRL);
    assert!(
        h.find::<Button<Msg>>("Save").is_some(),
        "closing a dirty document asks whether to save"
    );
    assert!(h.find::<Button<Msg>>("Don't Save").is_some());
    let scratch = review_dir();
    h.render()
        .save_png(&scratch.join("a8-close.png"))
        .expect("save the close prompt snapshot");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(h.find::<Button<Msg>>("Save").is_none());
    assert!(h.app().documents.iter().any(|document| document.key == doc));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &name_path).unwrap(),
        Value::Str(new_name.clone())
    );

    // Don't Save reverts the unsaved edits and destroys the document panel.
    h.press_key(InputKey::F(4), Modifiers::CTRL);
    assert!(h.find::<Button<Msg>>("Save").is_some());
    h.press_key(InputKey::Char('n'), Modifiers::NONE);
    assert!(h.find::<Button<Msg>>("Save").is_none());
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "Don't Save closes the document"
    );
    assert!(
        !h.ui()[dock].document_order().contains(&doc_id.as_str()),
        "No closes the document tab"
    );
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &name_path).unwrap(),
        Value::Str(old_name.clone()),
        "Don't Save reverts the document's unsaved edits"
    );
    let text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read saved NPC file");
    assert!(
        !text.contains(&new_name),
        "Don't Save does not write the file"
    );

    // Reopening builds the document fresh; Save (the default) saves and destroys the panel.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    assert!(h.app().documents.iter().any(|document| document.key == doc));
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: name_path.clone(),
        value: new_name.clone(),
        coalesce: false,
    }));
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    h.press_key(InputKey::F(4), Modifiers::CTRL);
    assert!(h.find::<Button<Msg>>("Save").is_some());
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(h.find::<Button<Msg>>("Save").is_none());
    assert!(
        !h.app().documents.iter().any(|document| document.key == doc),
        "Save closes the document"
    );
    assert!(
        !h.ui()[dock].document_order().contains(&doc_id.as_str()),
        "Yes closes the document tab"
    );
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read saved NPC file");
    assert!(text.contains(&new_name), "Save saves the project: {text}");
}

// ---------------------------------------------------------------------------
// M4.7 W1: shell layout, welcome page, Problems columns, dialogs, tree, tooltips
// ---------------------------------------------------------------------------

#[test]
fn m47_w1_welcome_open_dialog_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w1_welcome_open_dialog_and_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m47_w1_welcome_open_dialog_and_screenshots: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("m47-w1-welcome");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);

    let _hooks = TestHooks::set(Some(config), None);
    let mut settings = Settings {
        reopen_last_project: false,
        ..Settings::default()
    };
    settings.add_recent("/projects/example/other-project");
    settings.add_recent(&project_dir.to_string_lossy());
    settings.save().expect("seed recent projects");

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let _ = h.render();

    assert!(h.app().open.is_none());
    assert!(
        h.app().welcome_panel.is_some(),
        "the welcome page is shown when no project is open"
    );
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h.widgets::<bevel::LinkLabel<Msg>>();
    let captions: Vec<String> = links
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        captions.iter().any(|caption| caption.contains("project")),
        "welcome page lists recent projects: {captions:?}"
    );
    let buttons: Vec<Handle<Button<Msg>>> = h.widgets::<Button<Msg>>();
    let mut enabled = Vec::new();
    for button in &buttons {
        if h.ui()[*button].is_enabled() {
            enabled.push(h.ui()[*button].caption().replace('&', ""));
        }
    }
    assert!(
        enabled
            .iter()
            .any(|caption| caption.contains("New Project")),
        "welcome page has an enabled New Project entry: {enabled:?}"
    );
    assert!(
        enabled.iter().any(|caption| caption.contains("Import")),
        "welcome page has an enabled Import entry: {enabled:?}"
    );
    save_app_screenshot(&mut h, "m47-w1-welcome.png");

    // Open Project dialog: Browse… uses bevel's FileDialog; recent list is populated.
    h.send(Msg::Menu(MenuMsg::OpenProject));
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().open_dialog, "Open Project dialog is open");
    let lists: Vec<Handle<bevel::ListView<Msg>>> = h.widgets::<bevel::ListView<Msg>>();
    assert!(
        lists.iter().any(|list| h.ui()[*list].len() == 2),
        "Open Project dialog lists the two recent projects"
    );
    save_app_screenshot(&mut h, "m47-w1-open-dialog.png");

    let browse = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| h.ui()[*button].caption().contains("Browse"))
        .expect("Browse button in the Open Project dialog");
    h.click_widget(browse);
    let _ = h.render();
    assert!(
        h.app().open_file_dialog.is_some(),
        "Browse… opens bevel's Open FileDialog"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().open_dialog,
        "canceling Browse keeps Open Project open"
    );
    assert!(h.app().open_file_dialog.is_none());

    // Choosing eostudio.toml fills the edit with its containing project folder.
    let manifest = project_dir.join("eostudio.toml");
    h.send(Msg::Project(crate::msg::ProjectMsg::OpenFileDialogResult(
        bevel::FileDialogResult::Open {
            path: manifest.to_string_lossy().into_owned(),
            filter: 0,
            read_only: false,
        },
    )));
    let _ = h.render();
    assert_eq!(
        h.app().open_dialog_path.trim(),
        project_dir.to_string_lossy(),
        "picking eostudio.toml normalizes to the project folder"
    );
    let edit = h.app().open_dialog_edit.expect("dialog edit handle");
    assert_eq!(h.ui()[edit].text(), project_dir.to_string_lossy());

    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(!h.app().open_dialog, "Esc closes the Open Project dialog");

    // Clicking a recent-project link opens that project and removes the welcome page.
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h.widgets::<bevel::LinkLabel<Msg>>();
    let recent_link = links
        .into_iter()
        .find(|link| h.ui()[*link].caption().contains("m47-w1-welcome"))
        .expect("recent project link");
    h.click_widget(recent_link);
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "clicking a recent project opens it"
        );
    }
    let _ = h.render();
    assert!(h.app().welcome_panel.is_none());
}

#[test]
fn m47_w1_problems_tree_tooltips_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w1_problems_tree_tooltips_and_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping m47_w1_problems_tree_tooltips_and_screenshots: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("m47-w1-shell");
    let config_1600 = temp.path.join("config-1600");
    let config_900 = temp.path.join("config-900");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config_1600).expect("create config-1600");
    fs::create_dir_all(&config_900).expect("create config-900");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);

    let hooks = TestHooks::set(Some(config_1600.clone()), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    // Problems dock gets a responsive default share and the editor gets the rest.
    let dock = h.app().dock;
    let expected_1600 = crate::shell::dock::default_bottom_height(h.ui(), dock);
    let layout = h.ui().dock_layout(dock).expect("dock layout");
    assert_eq!(
        layout.sizes.bottom, expected_1600,
        "default Problems dock height follows the window height"
    );
    save_app_screenshot(&mut h, "m47-w1-problems-1600.png");

    // Location shows the display name plus coordinates, never paths or repeated paths.
    let view = h.app().problem_state.view.clone();
    assert!(!view.is_empty(), "the test project has validation problems");
    for row in view.iter() {
        assert!(
            !row.location.contains("maps/") && !row.location.contains("warps["),
            "Location column is a display name, not a path: {:?}",
            row.location
        );
        assert!(
            row.location.len() < 90,
            "Location stays compact: {:?}",
            row.location
        );
    }
    let map_row = view
        .iter()
        .find(|row| {
            matches!(
                &row.problem.location,
                Location::Map {
                    x: Some(_),
                    y: Some(_),
                    ..
                }
            )
        })
        .expect("a map problem with coordinates");
    let Location::Map { key: map_key, .. } = &map_row.problem.location else {
        unreachable!()
    };
    let map_name = crate::tooltips::display_name(&project, "maps", map_key);
    assert!(
        map_row.location.starts_with(&map_name) && map_row.location.ends_with(')'),
        "map location {:?} starts with {map_name:?} and ends with coordinates",
        map_row.location
    );

    // Hovering a Problems row shows the full location and message in its tooltip.
    let list = h.app().problems_list;
    let rect = h.widget_rect(list).expect("Problems list visible");
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    let mut row_point = None;
    for dy in 0..rect.height {
        if h.ui()[list].hit_test(Point::new(80, dy), font.as_ref(), &metrics) == Some(0) {
            row_point = Some(Point::new(rect.x + 80, rect.y + dy));
            break;
        }
    }
    let row_point = row_point.expect("first Problems row visible");
    h.pointer_move(row_point);
    h.run_timers_after(Duration::from_millis(700));
    let _ = h.render();
    let row_tip = h.ui().tooltip_text().unwrap_or("").to_owned();
    assert!(
        row_tip.contains("Location:"),
        "row tooltip has location: {row_tip}"
    );
    assert!(
        row_tip.contains("Message:"),
        "row tooltip has message: {row_tip}"
    );
    h.pointer_leave();
    let _ = h.render();

    // Item editor at 1600x900 shows the larger editor area under the 120 px dock.
    let item_key = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("a weapon item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let _ = m47_v1_select_tab(&mut h, &item_doc, "General");
    let _ = h.render();
    let editor_height = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("item editor");
        h.widget_rect(editor.root)
            .expect("editor root visible")
            .height
    };
    assert!(
        editor_height > 520,
        "editor area gets the freed height: {editor_height}"
    );
    save_app_screenshot(&mut h, "m47-w1-item-editor-1600.png");

    // Map node tooltip: name, size, warp/NPC/item counts.
    let map_key = find_town_map(&project).expect("a town map");
    m47_v1_tree_set_filter(&mut h, map_key.as_str());
    let tree = h.app().project_tree;
    let map_node = h.ui()[tree]
        .find(&format!("map:{}", map_key.as_str()))
        .expect("map tree node");
    let map_point = m47_v1_tree_point(&mut h, map_node).expect("map node visible");
    let map_tip = h
        .app()
        .tree
        .tooltip_for_node(map_node)
        .expect("map tooltip");
    let map_text = map_tip.lines().join("\n");
    assert!(map_text.contains("Size:"), "{map_text}");
    assert!(map_text.contains("Warps:"), "{map_text}");
    assert!(map_text.contains("NPC spawns:"), "{map_text}");
    assert!(map_text.contains("Items:"), "{map_text}");
    h.pointer_move(map_point);
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "map tooltip is shown");
    save_app_screenshot(&mut h, "m47-w1-map-tree-tooltip.png");
    h.pointer_leave();
    let _ = h.render();
    m47_v1_tree_clear_filter(&mut h);

    // Table node context menu: Expand all / Collapse all.
    let table_node = h.ui()[tree].find("table:items").expect("Items table node");
    let table_point = m47_v1_tree_point(&mut h, table_node).expect("table node visible");
    h.right_click(table_point);
    let _ = h.render();
    let menu_items = h.menu_items();
    assert!(
        menu_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").contains("Expand All")),
        "table context menu has Expand all: {menu_items:?}"
    );
    assert!(
        menu_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").contains("Collapse All")),
        "table context menu has Collapse all: {menu_items:?}"
    );
    save_app_screenshot(&mut h, "m47-w1-table-context-menu.png");
    m47_v1_close_menus(&mut h);
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::ExpandAll,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    assert!(
        h.ui()[tree]
            .find("table:items")
            .is_some_and(|node| h.ui()[tree].is_expanded(node)),
        "Expand all opens the table"
    );
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::CollapseAll,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    assert!(
        !h.ui()[tree]
            .find("table:items")
            .is_some_and(|node| h.ui()[tree].is_expanded(node)),
        "Collapse all closes the table"
    );

    // Item tooltip: library name instead of raw graphic id, no zero Used by line.
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let item_tip_key = f7_find_graphic_record(&project, &source, "items");
    let item_name = f7_record_name(&project, "items", &item_tip_key);
    let item_filter = unique_name_filter(&item_name, &goto_haystacks(&project))
        .unwrap_or_else(|| item_tip_key.as_str().to_owned());
    m47_v1_tree_set_filter(&mut h, &item_filter);
    let item_node = h.ui()[tree]
        .find(&format!("record:items:{}", item_tip_key.as_str()))
        .expect("item tree node");
    let item_point = m47_v1_tree_point(&mut h, item_node).expect("item node visible");
    let item_tip = h
        .app()
        .tree
        .tooltip_for_node(item_node)
        .expect("item tooltip");
    let item_text = item_tip.lines().join("\n");
    assert!(!item_text.contains("Used by: 0"), "{item_text}");
    let graphic_line = item_tip
        .lines()
        .iter()
        .find(|line| line.starts_with("Graphic:"))
        .unwrap_or_else(|| panic!("item tooltip has a Graphic line: {item_text}"));
    let graphic_library = graphic_line
        .strip_prefix("Graphic:")
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or("");
    assert!(
        !graphic_library.is_empty() && !graphic_library.chars().all(|ch| ch.is_ascii_digit()),
        "Graphic line names its library: {graphic_line}"
    );
    h.pointer_move(item_point);
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "item tooltip is shown");
    save_app_screenshot(&mut h, "m47-w1-item-tooltip.png");
    h.pointer_leave();
    let _ = h.render();
    m47_v1_tree_clear_filter(&mut h);

    // NPC tooltip: quest names not raw keys, graphic library names, no zero Used by.
    let quest_npc = project.tables.get("npcs").and_then(|npcs| {
        m47_v1_sorted_keys(&project, "npcs")
            .into_iter()
            .find_map(|key| {
                let record = npcs.get(&key)?;
                if !matches!(record.get("type"), Some(Value::Enum(kind)) if kind == "Quest") {
                    return None;
                }
                let Some(Value::Ref(RefValue::Key(quest_key))) = record.get("behavior_id") else {
                    return None;
                };
                project
                    .quests
                    .contains_key(quest_key)
                    .then_some((key, quest_key.clone()))
            })
    });
    let npc_key = quest_npc
        .as_ref()
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| {
            m46_find_shop_npc(&project)
                .or_else(|| m46_find_monster_with_drops(&project))
                .unwrap_or_else(|| f7_find_graphic_record(&project, &source, "npcs"))
        });
    let npc_name = f7_record_name(&project, "npcs", &npc_key);
    let npc_filter = unique_name_filter(&npc_name, &goto_haystacks(&project))
        .unwrap_or_else(|| npc_key.as_str().to_owned());
    m47_v1_tree_set_filter(&mut h, &npc_filter);
    let npc_node = h.ui()[tree]
        .find(&format!("record:npcs:{}", npc_key.as_str()))
        .unwrap_or_else(|| panic!("NPC tree node for {npc_key}"));
    let npc_point = m47_v1_tree_point(&mut h, npc_node).expect("NPC node visible");
    let npc_tip = h
        .app()
        .tree
        .tooltip_for_node(npc_node)
        .expect("NPC tooltip");
    let npc_text = npc_tip.lines().join("\n");
    assert!(!npc_text.contains("Used by: 0"), "{npc_text}");
    assert!(!npc_text.contains("Quest: quest_"), "{npc_text}");
    if let Some((_, quest_key)) = &quest_npc {
        let quest_name = crate::tooltips::quest_display_name(&project, quest_key);
        assert!(
            npc_text.contains(&format!("Quest: {quest_name}")),
            "NPC tooltip shows the quest's name: {npc_text}"
        );
    }
    h.pointer_move(npc_point);
    h.run_timers_after(Duration::from_millis(800));
    let _ = h.render();
    assert!(h.ui().has_tooltip(), "NPC tooltip is shown");
    save_app_screenshot(&mut h, "m47-w1-npc-tooltip.png");
    h.pointer_leave();
    let _ = h.render();
    m47_v1_tree_clear_filter(&mut h);

    // Collapsing Problems frees the editor height; expanding restores it.
    let item_editor_root = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("item editor");
        editor.root
    };
    let before = h.widget_rect(item_editor_root).expect("editor root").height;
    let collapse = h.app().problem_state.collapse_button;
    h.click_widget(collapse);
    let _ = h.render();
    assert!(
        h.app().problem_state.collapsed,
        "Collapse collapses Problems to its title bar"
    );
    assert_eq!(
        h.ui()[dock].panel_state(crate::shell::dock::PROBLEMS_ID),
        Some(bevel::DockPanelState::Docked),
        "the collapsed Problems dock keeps its title bar"
    );
    let collapsed_height = h.widget_rect(item_editor_root).expect("editor root").height;
    assert!(
        collapsed_height > before + 40,
        "collapsed Problems frees editor height: {before} -> {collapsed_height}"
    );
    save_app_screenshot(&mut h, "m47-w1-problems-collapsed.png");
    h.send(Msg::Problems(ProblemsMsg::ToggleCollapsed));
    let _ = h.render();
    assert!(!h.app().problem_state.collapsed);
    assert_eq!(
        h.ui()[dock].panel_state(crate::shell::dock::PROBLEMS_ID),
        Some(bevel::DockPanelState::Docked)
    );

    // A changed Problems height is remembered in settings and restored on startup.
    if let Some(mut layout) = h.ui().dock_layout(dock) {
        layout.sizes.bottom = 152;
        h.ui().apply_dock_layout(dock, &layout);
    }
    h.send(Msg::Dock(crate::msg::DockMsg::LayoutChanged));
    let _ = h.render();
    assert_eq!(h.app().settings.problems_dock_height, Some(152));
    assert_eq!(
        Settings::load().problems_dock_height,
        Some(152),
        "Problems height persisted in settings"
    );
    drop(h);
    drop(hooks);

    // 900x700: Message column stays visible; Problems pane screenshot.
    let hooks = TestHooks::set(Some(config_900), Some(project_dir));
    let mut h = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 900, 700);
    let _ = h.render();
    let _ = h.render();
    let list = h.app().problems_list;
    let rect = h
        .widget_rect(list)
        .expect("Problems list visible at 900x700");
    let columns: Vec<i32> = h.ui()[list]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .collect();
    assert_eq!(columns.len(), 4);
    assert!(
        columns.iter().sum::<i32>() <= rect.width,
        "Problems columns fit without horizontal scrolling at 900x700: {columns:?} in {}",
        rect.width
    );
    let message_start: i32 = columns[0] + columns[1] + columns[2];
    assert!(
        message_start + 120 < rect.width,
        "Message column is visible at 900x700: {columns:?} in {}",
        rect.width
    );
    assert!(
        rect.height >= 48,
        "Problems list shows about three rows: {rect:?}"
    );
    save_app_screenshot(&mut h, "m47-w1-problems-900.png");

    // The restored height from the other config shouldn't leak; a fresh config
    // shrinks the default dock with the smaller window.
    let dock = h.app().dock;
    let expected_900 = crate::shell::dock::default_bottom_height(h.ui(), dock);
    let layout = h.ui().dock_layout(dock).expect("900 dock layout");
    assert_eq!(layout.sizes.bottom, expected_900);
    assert!(
        expected_900 < expected_1600,
        "smaller window gets a smaller default bottom dock: {expected_900} vs {expected_1600}"
    );
    drop(h);
    drop(hooks);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_project_open() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_project_open: test data is missing");
        return;
    };
    let temp = TempDir::new("perf-open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    {
        let root = project_dir.to_string_lossy();
        let t = std::time::Instant::now();
        let project = Project::load(&NativeFs, &root).expect("profile load");
        let load_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let refs = RefIndex::build(&project);
        let refs_ms = t.elapsed().as_secs_f64() * 1000.0;
        let t = std::time::Instant::now();
        let problems = validate::validate(&project, &refs);
        let validate_ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "profile open phases: Project::load {load_ms:.1} ms, RefIndex::build {refs_ms:.1} ms, validate {validate_ms:.1} ms ({} problems)",
            problems.len()
        );
    }
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let shell_start = std::time::Instant::now();
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "project load timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let shell_ms = shell_start.elapsed().as_secs_f64() * 1000.0;
    let load_ms = h.app().open.as_ref().expect("project open").load_ms;
    eprintln!("perf project load: {load_ms} ms; open to interactive shell: {shell_ms:.1} ms");
    perf_budget("project open to interactive shell", shell_ms, 1000.0, true);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_save_after_one_edit_writes_one_file() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_save_after_one_edit_writes_one_file: test data is missing");
        return;
    };
    let temp = TempDir::new("perf-save");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let before = tree_contents(&project_dir);
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let npc_key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let target = RecordRef::new("npcs", npc_key.clone());
    let path = FieldPath::new("drops[0].drops[0].rate");
    let old = edit::value_at(&project, &target, &path).expect("drop rate value");
    let Value::Int(rate) = old else {
        panic!("drop rate is an int: {old:?}");
    };
    let new_rate = if rate < 64000 { rate + 1 } else { rate - 1 };
    h.send(Msg::Command(CommandMsg::Apply {
        doc,
        command: Command::SetValue {
            target,
            path,
            old,
            new: Value::Int(new_rate),
        },
        coalesce: false,
    }));
    assert_eq!(
        tree_contents(&project_dir),
        before,
        "one edit only dirties memory before save"
    );
    let started = Instant::now();
    h.send(Msg::Menu(MenuMsg::Save));
    let save_ms = started.elapsed().as_secs_f64() * 1000.0;
    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    eprintln!("perf save after one edit: {save_ms:.3} ms, changed files: {changed:?}");
    assert_eq!(changed, vec![format!("npcs/{npc_key}.toml")]);
    perf_budget("save after one edit", save_ms, 100.0, true);
}

fn r5_visible_button(h: &mut Harness<App>, caption: &str) -> Option<Handle<Button<Msg>>> {
    h.widgets::<Button<Msg>>().into_iter().find(|button| {
        let text = h.ui()[*button].caption().replace('&', "");
        // A dialog opened by a background message has no layout until the next
        // render: a click on its 0x0 rectangle would miss the button.
        text == caption
            && h.widget_rect(*button)
                .is_some_and(|rect| rect.width > 0 && rect.height > 0)
    })
}

fn r5_assert_no_waiting_actions(h: &Harness<App>) {
    assert!(
        !h.app().has_pending_after_save_actions_for_test(),
        "no waiting post-save actions remain once no question is open"
    );
}

fn r5_start_held_save_exit_and_dirty_tab(label: &str) -> Option<R5ExitSaveFixture> {
    use crate::dialogs::messages::WorkMsg;
    let (mut h, temp, hooks, project) = g1_import_project(label)?;
    let npc_a = npc_with_drops(&project).expect("an NPC with drops");
    let npc_b = project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.keys().find(|key| **key != npc_a).cloned())
        .expect("a second NPC");
    let doc_a = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_a,
    };
    let doc_b = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_b,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc_a.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc_a,
        path: FieldPath::new("name"),
        value: "Saved First".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        r5_visible_button(&mut h, "Save").is_none(),
        "Exit waits behind the active save"
    );
    h.send(Msg::Document(DocumentMsg::Open(doc_b.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc_b.clone(),
        path: FieldPath::new("name"),
        value: "Dirty Tab".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Dock(crate::msg::DockMsg::CloseRequested(
        doc_b.panel_id(),
    )));
    let _ = h.render();
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "the dirty tab's close prompt is open"
    );
    Some((h, temp, hooks, doc_b, hold))
}

#[test]
fn r5_exit_waiting_runs_after_tab_close_prompt_answer() {
    let Some((mut h, _temp, _hooks, _doc_b, hold)) =
        r5_start_held_save_exit_and_dirty_tab("r5-exit-tab-answer")
    else {
        eprintln!("skipping r5_exit_waiting_runs_after_tab_close_prompt_answer: test data missing");
        return;
    };
    let main_form = h.app().form;
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the held save finished while the tab close prompt is open"
    );
    assert!(
        h.app().has_pending_after_save_actions_for_test(),
        "the waiting Exit is held until the tab question is answered"
    );
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "the tab's close prompt stays open after the save finishes"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("tab prompt Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.form_state(main_form).is_some() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    assert_eq!(
        h.form_state(main_form),
        None,
        "answering the tab prompt runs the waiting Exit at once"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_exit_waiting_is_dropped_when_tab_close_prompt_is_canceled() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, _doc_b, hold)) =
        r5_start_held_save_exit_and_dirty_tab("r5-exit-tab-cancel")
    else {
        eprintln!(
            "skipping r5_exit_waiting_is_dropped_when_tab_close_prompt_is_canceled: test data missing"
        );
        return;
    };
    let main_form = h.app().form;
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the held save finished while the tab close prompt is open"
    );
    assert!(
        h.app().has_pending_after_save_actions_for_test(),
        "the waiting Exit is still in the list before the question is answered"
    );
    assert!(
        r5_wait_visible_button(&mut h, "Cancel"),
        "the tab's close prompt stays open"
    );
    let cancel = r5_visible_button(&mut h, "Cancel").expect("tab prompt Cancel");
    h.click_widget(cancel);
    let _ = h.render();
    assert!(
        h.form_state(main_form).is_some(),
        "Cancel keeps the app open"
    );
    assert!(h.app().open.is_some(), "Cancel keeps the project open");
    r5_assert_no_waiting_actions(&h);
    // A later save must not trigger the canceled Exit.
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: false,
        hold: None,
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(
        h.form_state(main_form).is_some(),
        "a later save does not fire the canceled Exit"
    );
    r5_assert_no_waiting_actions(&h);
}

fn r5_wait_visible_button(h: &mut Harness<App>, caption: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if r5_visible_button(h, caption).is_some() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
}

type R5ExitSaveFixture = (
    Harness<App>,
    TempDir,
    TestHooks,
    DocKey,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);

/// Starts a held asynchronous save from an Exit prompt after one edit.
fn r5_start_exit_save(label: &str) -> Option<R5ExitSaveFixture> {
    use crate::dialogs::messages::WorkMsg;
    let (mut h, temp, hooks, project) = g1_import_project(label)?;
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("unsaved prompt Save");
    h.click_widget(save);
    let _ = h.render();
    edit(&mut h, "Edited During Save");
    Some((h, temp, hooks, doc, hold))
}

fn r5_start_save_then_edit_during(label: &str, full: bool) -> Option<R5ExitSaveFixture> {
    use crate::dialogs::messages::WorkMsg;
    let (mut h, temp, hooks, project) = if full {
        g1_import_project_full(label)?
    } else {
        g1_import_project(label)?
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    edit(&mut h, "Edited During Save");
    Some((h, temp, hooks, doc, hold))
}

#[test]
fn r5_exit_dont_save_while_save_held_does_not_ask_again() {
    let Some((mut h, _temp, _hooks, _doc, hold)) =
        r5_start_save_then_edit_during("r5-exit-discard-held", false)
    else {
        eprintln!(
            "skipping r5_exit_dont_save_while_save_held_does_not_ask_again: test data missing"
        );
        return;
    };
    let main_form = h.app().form;
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "Exit asks about the edit made during the save"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    assert!(
        h.app().save_in_progress_for_test(),
        "the original save is still held"
    );
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the held save finished"
    );
    assert_eq!(
        h.form_state(main_form),
        None,
        "Don't Save exits without asking a second time when the save finishes"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_close_project_dont_save_while_save_held_does_not_ask_again() {
    let Some((mut h, _temp, _hooks, _doc, hold)) =
        r5_start_save_then_edit_during("r5-close-discard-held", false)
    else {
        eprintln!(
            "skipping r5_close_project_dont_save_while_save_held_does_not_ask_again: test data missing"
        );
        return;
    };
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "Close Project asks about the edit made during the save"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the held save finished"
    );
    assert!(
        h.app().open.is_none(),
        "Don't Save closes the project without asking a second time when the save finishes"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_exit_queued_without_discard_still_asks_for_later_edits() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r5-exit-later-edit") else {
        eprintln!(
            "skipping r5_exit_queued_without_discard_still_asks_for_later_edits: test data missing"
        );
        return;
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    // Exit without an unsaved-changes decision while the save still matches
    // the model; then make a new edit before the save finishes.
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        r5_visible_button(&mut h, "Save").is_none(),
        "Exit waits for the active save without asking yet"
    );
    edit(&mut h, "Edited After Exit");
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "an edit made after Exit without a discard decision is still asked about"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    assert_eq!(h.form_state(h.app().form), None);
    r5_assert_no_waiting_actions(&h);
}

#[cfg(unix)]
fn r5_failed_save_with_discard_waiting_keeps_app_open(label: &str, close_project: bool) {
    use std::os::unix::fs::PermissionsExt;
    struct RestoreModes(Vec<(PathBuf, u32)>);
    impl Drop for RestoreModes {
        fn drop(&mut self) {
            for (path, mode) in &self.0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(*mode));
            }
        }
    }
    let Some((mut h, _temp, _hooks, doc, hold)) = r5_start_save_then_edit_during(label, true)
    else {
        eprintln!("skipping {label}: test data missing");
        return;
    };
    let main_form = h.app().form;
    let root = project_root(&h);
    let DocKey::Record { key, .. } = &doc else {
        panic!("NPC document key");
    };
    let npc_path = root.join(format!("npcs/{}.toml", key.as_str()));
    let npc_rel = format!("npcs/{}.toml", key.as_str());
    crate::recovery::snapshot_now_for_test(h.app()).expect("recovery snapshot");
    assert!(
        crate::recovery::session_dirs_for_test(&root)
            .iter()
            .any(|dir| crate::recovery::newest_snapshot_dir_for_test(dir).is_some()),
        "{label}: a recovery snapshot exists before the failed save"
    );
    if close_project {
        h.send(Msg::Menu(MenuMsg::CloseProject));
    } else {
        h.send(Msg::Menu(MenuMsg::Exit));
    }
    let _ = h.render();
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "{label}: asks before discarding"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    assert!(
        h.app().save_in_progress_for_test(),
        "{label}: the save is still held while the failure is set up"
    );
    let mut restore = Vec::new();
    for path in [root.clone(), root.join("npcs"), npc_path.clone()] {
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        restore.push((path, mode));
    }
    let _restore = RestoreModes(restore);
    fs::set_permissions(&npc_path, fs::Permissions::from_mode(0o444))
        .expect("make NPC file read-only");
    fs::set_permissions(root.join("npcs"), fs::Permissions::from_mode(0o555))
        .expect("make NPC folder read-only");
    fs::set_permissions(&root, fs::Permissions::from_mode(0o555))
        .expect("make project folder read-only");
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "{label}: the failing save finished"
    );
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("Save failed") && output.contains("Could not save the project"),
        "{label}: the failure is reported: {output}"
    );
    assert!(
        h.form_state(main_form).is_some(),
        "{label}: the window stays open after the failed save"
    );
    assert!(
        h.app().open.is_some(),
        "{label}: the project stays open after the failed save"
    );
    assert!(
        h.find::<Button<Msg>>("OK").is_some(),
        "{label}: the normal Could not save message box is shown"
    );
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Could not save the project")),
        "{label}: the message box names the failed save: {labels:?}"
    );
    let open = h.app().open.as_ref().expect("project open");
    assert!(
        open.project.is_dirty(),
        "{label}: the unwritten changes stay dirty"
    );
    assert!(
        open.project
            .pending_save_paths()
            .iter()
            .any(|path| path == &npc_rel),
        "{label}: the unwritten NPC file stays pending"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "{label}: the document stays dirty"
    );
    assert!(
        crate::recovery::session_dirs_for_test(&root)
            .iter()
            .any(|dir| crate::recovery::newest_snapshot_dir_for_test(dir).is_some()),
        "{label}: the recovery snapshot is still there after the failed save"
    );
    let ok = h.find::<Button<Msg>>("OK").expect("message box OK");
    h.click_widget(ok);
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("OK").is_none(),
        "{label}: the error message box closes"
    );
    // With no save running now, Don't Save closes immediately.
    if close_project {
        h.send(Msg::Menu(MenuMsg::CloseProject));
    } else {
        h.send(Msg::Menu(MenuMsg::Exit));
    }
    let _ = h.render();
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "{label}: the user can choose Don't Save again"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "{label}: no save is running after the failed attempt"
    );
    if close_project {
        assert!(
            h.app().open.is_none(),
            "{label}: the second Close Project + Don't Save closes"
        );
    } else {
        assert_eq!(
            h.form_state(main_form),
            None,
            "{label}: the second Exit + Don't Save closes"
        );
    }
    r5_assert_no_waiting_actions(&h);
}

#[cfg(unix)]
#[test]
fn r5_discard_exit_stays_open_when_running_save_fails() {
    r5_failed_save_with_discard_waiting_keeps_app_open("r5-discard-fail-exit", false);
}

#[cfg(unix)]
#[test]
fn r5_discard_close_project_stays_open_when_running_save_fails() {
    r5_failed_save_with_discard_waiting_keeps_app_open("r5-discard-fail-close", true);
}

#[test]
fn r5_save_then_exit_rechecks_edits_made_during_save() {
    let Some((mut h, _temp, _hooks, _doc, hold)) = r5_start_exit_save("r5-exit-during-save") else {
        eprintln!("skipping r5_save_then_exit_rechecks_edits_made_during_save: test data missing");
        return;
    };
    let main_form = h.app().form;
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "the exit after a save asks about edits made while saving"
    );
    assert!(
        h.form_state(main_form).is_some(),
        "the app stays open until the question is answered"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    assert_eq!(
        h.form_state(main_form),
        None,
        "Don't Save continues the waiting exit without asking again"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_save_then_close_project_rechecks_edits_made_during_save() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r5-close-during-save") else {
        eprintln!("skipping r5_save_then_close_project_rechecks_edits: test data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("unsaved prompt Save");
    h.click_widget(save);
    let _ = h.render();
    edit(&mut h, "Edited During Save");
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "closing the project after a save asks about new edits"
    );
    assert!(
        h.app().open.is_some(),
        "the project stays open until the question is answered"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    assert!(
        h.app().open.is_none(),
        "Don't Save continues closing the project without asking again"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_save_then_switch_rechecks_edits_made_during_save() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r5-switch-during-save") else {
        eprintln!("skipping r5_save_then_switch_rechecks_edits: test data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    let other = project_root(&h);
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::OpenRecent(other)));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("unsaved prompt Save");
    h.click_widget(save);
    let _ = h.render();
    edit(&mut h, "Edited During Save");
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(
        r5_wait_visible_button(&mut h, "Don't Save"),
        "switching projects after a save asks about new edits"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("Don't Save");
    h.click_widget(dont);
    let _ = h.render();
    let pending_load = h.app().pending_load;
    let open_some = h.app().open.is_some();
    let status_handle = h.app().status;
    let status_text = h.ui()[status_handle]
        .text(crate::shell::status::MESSAGE)
        .map(str::to_owned);
    let debug_state =
        format!("pending_load={pending_load:?} open={open_some} status={status_text:?}");
    assert!(
        h.app().pending_load.is_some() || h.app().open.is_none(),
        "Don't Save continues switching projects without asking again: {debug_state}"
    );
    r5_assert_no_waiting_actions(&h);
}

fn project_root(h: &Harness<App>) -> PathBuf {
    h.app().open.as_ref().expect("open project").path.clone()
}

#[test]
fn r5_edits_during_save_keep_document_and_title_markers_in_step() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r5-markers-during-save") else {
        eprintln!(
            "skipping r5_edits_during_save_keep_document_and_title_markers: test data missing"
        );
        return;
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    edit(&mut h, "Edited During Save");
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let status_handle = h.app().status;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let message = h.ui()[status_handle]
            .text(crate::shell::status::MESSAGE)
            .map(str::to_owned);
        if message.as_deref() == Some("Project saved") {
            break;
        }
        assert!(Instant::now() < deadline, "background save timed out");
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .map(|document| document.panel)
        .expect("npc panel");
    assert!(
        h.app().open.as_ref().unwrap().project.is_dirty(),
        "project stays dirty after an edit during the save"
    );
    assert!(h.app().has_unsaved_changes(), "the app has unsaved changes");
    assert!(
        h.ui()[panel].is_dirty(),
        "the document tab keeps its dirty marker"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "the document stays dirty until the second save"
    );
    // Saving again clears the markers and writes the second edit.
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: false,
        hold: None,
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(
        !h.app().open.as_ref().unwrap().project.is_dirty(),
        "project is clean after saving again"
    );
    assert!(!h.app().has_unsaved_changes(), "no unsaved changes remain");
    assert!(
        !h.ui()[panel].is_dirty(),
        "the document tab dirty marker clears"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| !document.dirty),
        "the document is clean after saving again"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_ctrl_z_while_save_is_held_stays_dirty_and_save_reloads_old_state() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r5-undo-during-save") else {
        eprintln!(
            "skipping r5_ctrl_z_while_save_is_held_stays_dirty_and_save_reloads_old_state: test data missing"
        );
        return;
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let target = RecordRef::new("npcs", key.clone());
    let before = edit::value_at(&project, &target, &FieldPath::new("name")).unwrap();
    let Value::Str(old_name) = before.clone() else {
        panic!("NPC name is a string: {before:?}");
    };
    let saved_name = format!("{old_name} Saved");
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: saved_name.clone(),
        coalesce: false,
    }));
    let _ = h.render();
    let name_edit = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    h.focus_widget(name_edit);
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    // Undo while the save of the edited state is still held.
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("project open");
        assert_eq!(
            edit::value_at(&open.project, &target, &FieldPath::new("name")).unwrap(),
            before,
            "Ctrl+Z restored the old name while the save is held"
        );
    }
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let status = h.app().status;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let message = h.ui()[status]
            .text(crate::shell::status::MESSAGE)
            .map(str::to_owned);
        if message.as_deref() == Some("Project saved") && !h.app().save_in_progress_for_test() {
            break;
        }
        assert!(Instant::now() < deadline, "background save timed out");
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .map(|document| document.panel)
        .expect("npc panel");
    assert!(
        h.app().open.as_ref().unwrap().project.is_dirty(),
        "the undone state is dirty against the file the save just wrote"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .pending_save_paths()
            .iter()
            .any(|path| path == &format!("npcs/{}.toml", key.as_str())),
        "the undone NPC file is scheduled for the next save"
    );
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .is_some_and(|document| document.dirty),
        "the document stays dirty after undo during save"
    );
    assert!(
        h.ui()[panel].is_dirty(),
        "the tab keeps its dirty marker after undo during save"
    );
    let npc_path = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .path
        .join(format!("npcs/{}.toml", key.as_str()));
    let disk_after_save = fs::read_to_string(&npc_path).expect("saved NPC file");
    assert!(
        disk_after_save.contains(&saved_name),
        "the held save wrote the edited name before the undo finished"
    );
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: false,
        hold: None,
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let open = h.app().open.as_ref().expect("project open");
    assert!(
        !open.project.is_dirty(),
        "second save clears the dirty state"
    );
    let disk_final = fs::read_to_string(&npc_path).expect("resaved NPC file");
    assert!(
        disk_final.contains(&old_name) && !disk_final.contains(&saved_name),
        "the second save wrote the undone state back to disk"
    );
    let root = open.path.to_string_lossy().into_owned();
    let loaded = Project::load(&NativeFs, &root).expect("reload project");
    assert_eq!(
        loaded
            .tables
            .get("npcs")
            .and_then(|records| records.get(&key)),
        open.project
            .tables
            .get("npcs")
            .and_then(|records| records.get(&key)),
        "reloading from disk matches the model after the follow-up save"
    );
    r5_assert_no_waiting_actions(&h);
}

fn r5_write_small_project(dir: &Path, title: &str, item_key: &str) {
    use eostudio_core::project::{Project, blank_record};
    let mut project = Project::from_preset("0.3.x", title).expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut item = blank_record(&schema);
    item.insert("name".into(), Value::Str(format!("{item_key} name")));
    let key = Key::new(item_key).expect("item key");
    project.insert_record("items", key.clone(), item);
    project
        .lock
        .insert_if_missing("items", key, 1)
        .expect("lock id");
    project.mark_lock_dirty();
    let root = dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save small project");
}

#[test]
fn r5_project_replaced_during_save_is_not_touched_by_finish_save() {
    use crate::dialogs::messages::WorkMsg;
    let temp = TempDir::new("r5-replace-during-save");
    let config = temp.path.join("config");
    let project_a = temp.path.join("project-a");
    let project_b = temp.path.join("project-b");
    fs::create_dir_all(&config).expect("config dir");
    r5_write_small_project(&project_a, "Project A", "item_a");
    r5_write_small_project(&project_b, "Project B", "item_b");
    let _hooks = TestHooks::set(Some(config), Some(project_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project A load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    let item_a = Key::new("item_a").unwrap();
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_a.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "A edited before save".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let hold_after = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: Some(hold_after.clone()),
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    // Wait until A's file was written while the save completion is still held.
    let a_path = project_a.join("items/item_a.toml");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !fs::read_to_string(&a_path)
        .unwrap_or_default()
        .contains("A edited before save")
    {
        assert!(Instant::now() < deadline, "A file was not written");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Switch to Project B, discarding the still-unsaved edit in the old window.
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let _ = h.render();
    let dont = r5_visible_button(&mut h, "Don't Save").expect("switch prompt Don't Save");
    h.click_widget(dont);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == project_b)
    {
        assert!(Instant::now() < deadline, "Project B did not open");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    hold_after.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    assert!(
        !h.app().save_in_progress_for_test(),
        "the old save finished"
    );
    let open = h.app().open.as_ref().expect("Project B stays open");
    assert_eq!(open.path, project_b);
    assert!(!open.project.is_dirty(), "Project B stays clean");
    assert_eq!(
        open.project.disk_baseline_hash("items/item_a.toml"),
        None,
        "the old save did not record its paths in the new project"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_old_save_failure_is_reported_and_waiting_exit_continues_after_project_replacement() {
    use crate::dialogs::messages::WorkMsg;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    struct RestoreModes(Vec<(PathBuf, u32)>);
    #[cfg(unix)]
    impl Drop for RestoreModes {
        fn drop(&mut self) {
            for (path, mode) in &self.0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(*mode));
            }
        }
    }
    let temp = TempDir::new("r5-old-save-failure-exit");
    let config = temp.path.join("config");
    let project_a = temp.path.join("project-a");
    let project_b = temp.path.join("project-b");
    fs::create_dir_all(&config).expect("config dir");
    r5_write_small_project(&project_a, "Project A", "item_a");
    r5_write_small_project(&project_b, "Project B", "item_b");
    let _hooks = TestHooks::set(Some(config), Some(project_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "Project A load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let item_a = Key::new("item_a").unwrap();
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_a.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "A edited before save".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    // Start the held save from the Exit prompt so Exit waits in active.after.
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("exit prompt Save");
    h.click_widget(save);
    let _ = h.render();
    assert!(h.app().save_in_progress_for_test());
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let _ = h.render();
    let dont = r5_visible_button(&mut h, "Don't Save").expect("switch prompt Don't Save");
    h.click_widget(dont);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == project_b)
    {
        assert!(Instant::now() < deadline, "Project B did not open");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    let main_form = h.app().form;
    let old_item = project_a.join("items/item_a.toml");
    #[cfg(unix)]
    let mut restore = Vec::new();
    #[cfg(unix)]
    for path in [project_a.clone(), project_a.join("items"), old_item.clone()] {
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        restore.push((path, mode));
    }
    #[cfg(unix)]
    let _restore = RestoreModes(restore);
    #[cfg(unix)]
    {
        fs::set_permissions(&old_item, fs::Permissions::from_mode(0o444))
            .expect("make old item read-only");
        fs::set_permissions(project_a.join("items"), fs::Permissions::from_mode(0o555))
            .expect("make old items folder read-only");
        fs::set_permissions(&project_a, fs::Permissions::from_mode(0o555))
            .expect("make old project folder read-only");
    }
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the old save finished"
    );
    let output = h.app().output_lines.join("\n");
    assert!(
        output.contains("Save failed"),
        "the old project's save failure is reported: {output}"
    );
    assert!(
        output.contains("item_a.toml") && output.contains("Item a"),
        "the failure names the failed file: {output}"
    );
    assert!(
        !output.contains("Finished saving the previous project"),
        "a failed old save is not reported as a clean finish: {output}"
    );
    #[cfg(unix)]
    assert_eq!(
        h.form_state(main_form),
        None,
        "the waiting Exit continues on the current project after the old save finishes"
    );
    #[cfg(not(unix))]
    let _ = main_form;
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_old_save_failure_after_switch_shows_message_box() {
    use crate::dialogs::messages::WorkMsg;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    struct RestoreModes(Vec<(PathBuf, u32)>);
    #[cfg(unix)]
    impl Drop for RestoreModes {
        fn drop(&mut self) {
            for (path, mode) in &self.0 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(*mode));
            }
        }
    }
    let temp = TempDir::new("r5-old-save-failure-box");
    let config = temp.path.join("config");
    let project_a = temp.path.join("project-a");
    let project_b = temp.path.join("project-b");
    fs::create_dir_all(&config).expect("config dir");
    r5_write_small_project(&project_a, "Project A", "item_a");
    r5_write_small_project(&project_b, "Project B", "item_b");
    let _hooks = TestHooks::set(Some(config), Some(project_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "Project A load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let item_a = Key::new("item_a").unwrap();
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_a,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "A edited before save".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert!(h.app().save_in_progress_for_test());
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let _ = h.render();
    let dont = r5_visible_button(&mut h, "Don't Save").expect("switch prompt Don't Save");
    h.click_widget(dont);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == project_b)
    {
        assert!(Instant::now() < deadline, "Project B did not open");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    let old_item = project_a.join("items/item_a.toml");
    #[cfg(unix)]
    let mut restore = Vec::new();
    #[cfg(unix)]
    for path in [project_a.clone(), project_a.join("items"), old_item.clone()] {
        let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        restore.push((path, mode));
    }
    #[cfg(unix)]
    let _restore = RestoreModes(restore);
    #[cfg(unix)]
    {
        fs::set_permissions(&old_item, fs::Permissions::from_mode(0o444))
            .expect("make old item read-only");
        fs::set_permissions(project_a.join("items"), fs::Permissions::from_mode(0o555))
            .expect("make old items folder read-only");
        fs::set_permissions(&project_a, fs::Permissions::from_mode(0o555))
            .expect("make old project folder read-only");
    }
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the old save finished"
    );
    assert!(
        h.find::<Button<Msg>>("OK").is_some(),
        "the failed old save shows the usual error message box"
    );
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        labels.iter().any(|label| {
            label.contains("Project A")
                && !label.contains("Project B")
                && label.contains("item_a.toml")
                && label.contains("changes were not saved completely")
        }),
        "the message box names the old project and file and says its changes were not saved completely: {labels:?}"
    );
    let ok = h.find::<Button<Msg>>("OK").expect("message box OK");
    h.click_widget(ok);
    let _ = h.render();
    let open = h.app().open.as_ref().expect("Project B stays open");
    assert_eq!(open.path, project_b);
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_other_waiting_actions_are_dropped_after_project_replacement() {
    use crate::dialogs::messages::WorkMsg;
    let temp = TempDir::new("r5-old-save-drop-actions");
    let config = temp.path.join("config");
    let project_a = temp.path.join("project-a");
    let project_b = temp.path.join("project-b");
    fs::create_dir_all(&config).expect("config dir");
    r5_write_small_project(&project_a, "Project A", "item_a");
    r5_write_small_project(&project_b, "Project B", "item_b");
    let _hooks = TestHooks::set(Some(config), Some(project_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "Project A load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let item_a = Key::new("item_a").unwrap();
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_a,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Saved Before Close".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("close prompt Save");
    h.click_widget(save);
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let _ = h.render();
    let dont = r5_visible_button(&mut h, "Don't Save").expect("switch prompt Don't Save");
    h.click_widget(dont);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == project_b)
    {
        assert!(Instant::now() < deadline, "Project B did not open");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert!(
        !h.app().save_in_progress_for_test(),
        "the old save finished"
    );
    let open = h.app().open.as_ref().expect("Project B stays open");
    assert_eq!(open.path, project_b);
    assert!(
        h.app()
            .output_lines
            .join("\n")
            .contains("Finished saving the previous project"),
        "the old save finished cleanly"
    );
    r5_assert_no_waiting_actions(&h);
}

type R5SwitchExitFixture = (
    Harness<App>,
    TempDir,
    TestHooks,
    PathBuf,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
);

fn r5_start_switch_save_exit_then_edit(label: &str) -> Option<R5SwitchExitFixture> {
    use crate::dialogs::messages::WorkMsg;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_a = temp.path.join("project-a");
    let project_b = temp.path.join("project-b");
    fs::create_dir_all(&config).expect("config dir");
    r5_write_small_project(&project_a, "Project A", "item_a");
    r5_write_small_project(&project_b, "Project B", "item_b");
    let hooks = TestHooks::set(Some(config), Some(project_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "Project A load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let item_a = Key::new("item_a").unwrap();
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_a,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let edit = |h: &mut Harness<App>, value: &str| {
        h.send(Msg::Editor(EditorMsg::Str {
            doc: doc.clone(),
            path: FieldPath::new("name"),
            value: value.to_owned(),
            coalesce: false,
        }));
        let _ = h.render();
    };
    edit(&mut h, "Saved First");
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    // Switch Project asks Save; save starts held with the Switch action waiting.
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("switch prompt Save");
    h.click_widget(save);
    let _ = h.render();
    assert!(h.app().save_in_progress_for_test());
    // Exit while the save still matches the model: queued behind Switch.
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        r5_visible_button(&mut h, "Save").is_none(),
        "Exit waits for the active save without asking"
    );
    edit(&mut h, "Edited During Save");
    Some((h, temp, hooks, project_b, hold))
}

fn r5_visible_dialog_headings(h: &mut Harness<App>) -> Vec<String> {
    let labels: Vec<Handle<Label>> = h.widgets::<Label>();
    let mut headings = Vec::new();
    for label in labels {
        if h.widget_rect(label)
            .is_some_and(|rect| rect.width > 0 && rect.height > 0)
        {
            let caption = h.ui()[label].caption().to_owned();
            if caption.starts_with("Save changes before") {
                headings.push(caption);
            }
        }
    }
    headings
}

#[test]
fn r5_waiting_switch_and_exit_show_one_question_and_cancel_drops_the_rest() {
    let Some((mut h, _temp, _hooks, project_b, hold)) =
        r5_start_switch_save_exit_then_edit("r5-switch-exit-cancel")
    else {
        eprintln!(
            "skipping r5_waiting_switch_and_exit_show_one_question_and_cancel_drops_the_rest: test data missing"
        );
        return;
    };
    let main_form = h.app().form;
    let project_a = project_root(&h);
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let headings = r5_visible_dialog_headings(&mut h);
        if !headings.is_empty() || Instant::now() >= deadline {
            break;
        }
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let headings = r5_visible_dialog_headings(&mut h);
    assert_eq!(
        headings,
        vec!["Save changes before opening another project?".to_owned()],
        "only the first waiting action's question is shown: {headings:?}"
    );
    let cancel = r5_visible_button(&mut h, "Cancel").expect("switch prompt Cancel");
    h.click_widget(cancel);
    let _ = h.render();
    assert!(
        r5_visible_dialog_headings(&mut h).is_empty(),
        "Cancel drops the waiting Exit instead of showing a second question"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.path == project_a),
        "Cancel keeps the original project open"
    );
    assert!(
        r5_visible_button(&mut h, "Save").is_none(),
        "no stale prompt remains after Cancel"
    );
    // The dropped Exit did not fire; asking to Exit now shows one normal prompt.
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        r5_visible_dialog_headings(&mut h)
            .iter()
            .any(|heading| heading.contains("exiting EO Studio")),
        "a fresh Exit still asks about the unsaved edit"
    );
    let cancel = r5_visible_button(&mut h, "Cancel").expect("Exit prompt Cancel");
    h.click_widget(cancel);
    let _ = h.render();
    let _ = project_b;
    assert!(h.form_state(main_form).is_some());
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_waiting_switch_and_exit_run_in_order_after_answers() {
    let Some((mut h, _temp, _hooks, project_b, hold)) =
        r5_start_switch_save_exit_then_edit("r5-switch-exit-after-answer")
    else {
        eprintln!(
            "skipping r5_waiting_switch_and_exit_run_in_order_after_answers: test data missing"
        );
        return;
    };
    let main_form = h.app().form;
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let headings = r5_visible_dialog_headings(&mut h);
        if !headings.is_empty() || Instant::now() >= deadline {
            break;
        }
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let headings = r5_visible_dialog_headings(&mut h);
    assert_eq!(
        headings,
        vec!["Save changes before opening another project?".to_owned()],
        "the Switch question appears first, without the Exit question: {headings:?}"
    );
    let dont = r5_visible_button(&mut h, "Don't Save").expect("switch prompt Don't Save");
    h.click_widget(dont);
    let deadline = Instant::now() + Duration::from_secs(15);
    while h.form_state(main_form).is_some() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    assert_eq!(
        h.form_state(main_form),
        None,
        "after Don't Save switches, the waiting Exit runs and closes the app"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.path == project_b),
        "the Switch action completed before the Exit action"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_two_waiting_close_actions_are_kept_in_order() {
    use crate::dialogs::messages::WorkMsg;
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r5-two-waiting-actions") else {
        eprintln!("skipping r5_two_waiting_close_actions_are_kept_in_order: test data missing");
        return;
    };
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Saved Before Close".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    let main_form = h.app().form;
    // Close Project then Exit while the save is still running: both wait, in order.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let save = r5_visible_button(&mut h, "Save").expect("close prompt Save");
    h.click_widget(save);
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    hold.store(false, std::sync::atomic::Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app().save_in_progress_for_test() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    let _ = h.render();
    assert_eq!(
        h.form_state(main_form),
        None,
        "Exit queued behind Close Project still runs after the save"
    );
    r5_assert_no_waiting_actions(&h);
}

#[test]
fn r5_saving_shows_saving_and_exit_waits_for_background_flush() {
    use crate::dialogs::messages::WorkMsg;
    use std::sync::atomic::{AtomicBool, Ordering};

    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping r5_saving_shows_saving_and_exit_waits_for_background_flush: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("r5-async-save");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let name_edit = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    h.ui()[name_edit].set_text("Background Saved");
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Background Saved".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let hold = std::sync::Arc::new(AtomicBool::new(true));
    h.send(Msg::Work(WorkMsg::SetAsyncSaveForTest {
        enabled: true,
        hold: Some(hold.clone()),
        hold_after: None,
    }));
    let _ = h.render();
    let status = h.app().status;
    let message = |h: &mut Harness<App>| {
        h.ui()[status]
            .text(crate::shell::status::MESSAGE)
            .unwrap_or_default()
            .to_owned()
    };
    let path = project_dir.join(format!("npcs/{}.toml", key.as_str()));
    let before = fs::read_to_string(&path).expect("saved NPC file");
    assert!(!before.contains("Background Saved"));

    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    assert_eq!(
        message(&mut h),
        "Saving...",
        "status shows the background flush"
    );
    assert!(
        !fs::read_to_string(&path)
            .expect("old NPC file")
            .contains("Background Saved"),
        "the file is not written while the flush is held"
    );
    let main_form = h.app().form;
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        h.form_state(main_form).is_some(),
        "exit waits while the save is still flushing"
    );

    hold.store(false, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.form_state(main_form).is_some() && Instant::now() < deadline {
        let _ = h.wait_for_message(Duration::from_millis(20));
        let _ = h.render();
    }
    assert_eq!(
        h.form_state(main_form),
        None,
        "exit continues once the background save finishes"
    );
    r5_assert_no_waiting_actions(&h);
    assert!(
        fs::read_to_string(&path)
            .expect("written NPC file")
            .contains("Background Saved"),
        "the background save wrote the new contents before exiting"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_idle_requests_no_redraw_or_timers() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_idle_requests_no_redraw_or_timers: test data is missing");
        return;
    };
    let temp = TempDir::new("perf-idle");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    // Let the open-time validation debounce and first frame settle.
    h.run_timers_after(Duration::from_millis(500));
    h.render();
    assert!(
        h.app().documents.is_empty(),
        "no map or other document visible"
    );
    let started = Instant::now();
    let before = h.app().handled_messages;
    for _ in 0..2 {
        h.run_timers_after(Duration::from_secs(5));
        h.render();
    }
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let after = h.app().handled_messages;
    assert_eq!(
        after, before,
        "idle shell requests no repaint/timer wakeups (handled messages {before} -> {after} over 10 s simulated, {elapsed_ms:.1} ms wall)"
    );
    eprintln!(
        "perf idle: 0 wakeups over 10 s simulated (two 5 s timer skips and two renders, {elapsed_ms:.2} ms wall)"
    );
}

#[test]
fn m11_final_problems_selection_highlight_when_unfocused_and_focused() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_final_problems_selection_highlight: test data is missing");
        return;
    };
    let temp = TempDir::new("m11-final-problems-selection");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let list = h.app().problems_list;
    let panel = h.app().problems_panel;
    h.ui().activate_panel(panel);
    let _ = h.render();
    assert!(!h.ui()[list].is_empty(), "Problems has rows to select");
    let rect = h.widget_rect(list).expect("Problems list visible");
    let scheme = h.ui().scheme().clone();
    let count_color = |image: &bevel::testing::Image, color: bevel::Color| -> usize {
        let rgba = [color.r, color.g, color.b, color.a];
        let mut count = 0;
        for y in rect.y.max(0)..rect.bottom().min(image.height as i32) {
            for x in rect.x.max(0)..rect.right().min(image.width as i32) {
                if image.pixel(x as u32, y as u32) == rgba {
                    count += 1;
                }
            }
        }
        count
    };
    // Clear any focus from the list before selecting programmatically.
    let tree = h.app().project_tree;
    h.focus_widget(tree);
    h.ui()[list].select(None);
    let before = h.render();
    let before_inactive = count_color(&before, scheme.button_face);
    let before_highlight = count_color(&before, scheme.highlight);
    h.ui()[list].select(Some(0));
    let after = h.render();
    let after_inactive = count_color(&after, scheme.button_face);
    let after_highlight = count_color(&after, scheme.highlight);
    assert!(
        after_inactive > before_inactive + 1000,
        "unfocused Problems selection paints the inactive button-face row: {before_inactive} -> {after_inactive}"
    );
    assert!(
        after_highlight <= before_highlight + 8,
        "unfocused selection does not use the active highlight"
    );
    h.focus_widget(list);
    let focused = h.render();
    let focused_highlight = count_color(&focused, scheme.highlight);
    assert!(
        focused_highlight > after_highlight + 1000,
        "focused Problems selection paints the active highlight: {after_highlight} -> {focused_highlight}"
    );
}

// ---------------------------------------------------------------------------
// UX shell review: start page, empty workspace, editor/Problems layout at
// 1024x768 and 1920x1080.
// ---------------------------------------------------------------------------

#[test]
fn ux_shell_review_layouts_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_shell_review_layouts_and_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_shell_review_layouts_and_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("ux-shell-review");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = first_record_with_name(&project).1;
    let missing = temp.path.join("missing_project");
    seed_recent_settings(
        &config,
        &[
            project_dir.to_string_lossy().into_owned(),
            missing.to_string_lossy().into_owned(),
        ],
    );

    // Welcome start page at the review sizes.
    for (width, height) in [(1024, 768), (1366, 768), (1920, 1080)] {
        let hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        let form = h.app().form;
        h.ui().set_form_size(form, width, height);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-shell-welcome-{width}.png"));
        assert!(h.app().welcome_panel.is_some());
        drop(h);
        drop(hooks);
    }

    // Project open with no documents: calm placeholder and default dock sizes.
    for (width, height) in [(1024, 768), (1366, 768), (1920, 1080)] {
        let size_config = temp.path.join(format!("config-{width}"));
        fs::create_dir_all(&size_config).expect("create size config dir");
        seed_recent_settings(&size_config, &[project_dir.to_string_lossy().into_owned()]);
        let hooks = TestHooks::set(Some(size_config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let form = h.app().form;
        h.ui().set_form_size(form, width, height);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-shell-empty-{width}.png"));
        assert!(h.app().empty_panel.is_some(), "empty workspace placeholder");
        if width == 1024 {
            h.send(Msg::Help(HelpMsg::About));
            let _ = h.render();
            let _ = h.render();
            save_app_screenshot(&mut h, "ux-shell-about-1024.png");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            assert!(
                h.find::<Button<Msg>>("OK").is_none(),
                "About closes with Esc"
            );
            h.send(Msg::Help(HelpMsg::Help));
            let _ = h.render();
            let _ = h.render();
            save_app_screenshot(&mut h, "ux-shell-help-1024.png");
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            assert!(
                h.find::<Button<Msg>>("Close").is_none(),
                "Help closes with Esc"
            );
        }
        let dock = h.app().dock;
        let layout = h.ui().dock_layout(dock).expect("dock layout");
        let dock_rect = h.widget_rect(dock).expect("dock rect");
        let problems_list = h.app().problems_list;
        let problems_rect = h.widget_rect(problems_list).expect("problems rect");
        eprintln!(
            "ux-shell {width}x{height}: dock={dock_rect:?} bottom={} problems_list={problems_rect:?}",
            layout.sizes.bottom
        );

        // Open a record editor: the document area gets the bulk of the height.
        let doc = m47_v1_open_record(&mut h, "items", &item_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-shell-editor-{width}.png"));
        let editor_root = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .map(|editor| editor.root)
            .expect("item editor");
        let editor_rect = h.widget_rect(editor_root).expect("editor visible");
        eprintln!("ux-shell {width}x{height}: editor={editor_rect:?}");
        assert!(
            editor_rect.height > 320,
            "editor has room at {width}x{height}: {editor_rect:?}"
        );

        // Problems panel with grouped duplicates and plain messages.
        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        let _ = h.render();
        let list = h.app().problems_list;
        let count = h.ui()[list].len();
        h.ui()[list].select(Some(0));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("ux-shell-problems-{width}.png"));
        let view = h.app().problem_state.view.clone();
        let raw = h.app().problem_state.all().len();
        assert!(
            count <= raw,
            "Problems groups duplicate findings: {count} rows of {raw}"
        );
        assert!(
            view.iter().any(|row| row.count > 1),
            "the sample project has a grouped duplicate row"
        );
        if width == 1024 {
            // Find results use plain text in the Match column and restore the
            // Problems height when the bottom dock returns to Problems.
            let bottom_before = h.ui().dock_layout(dock).expect("layout").sizes.bottom;
            h.press_key(InputKey::Char('f'), Modifiers::CTRL);
            let _ = h.render();
            h.run_timers();
            h.type_text("wraith");
            let deadline = Instant::now() + Duration::from_secs(30);
            while h.app().find.is_searching()
                || !h.app().find.finished
                || h.app().find.results.is_empty()
            {
                assert!(Instant::now() < deadline, "find search timed out");
                h.run_timers();
            }
            let _ = h.render();
            let find_list = h.app().find.widgets.list;
            let rows = h.ui()[find_list].len();
            assert!(rows > 0, "wraith results appear");
            for row in 0..rows.min(12) {
                let item = h.ui()[find_list].item(row);
                let text = item.text(1);
                assert!(
                    !text.contains('[') && !text.contains(']'),
                    "Find Match column has no brackets: {text:?}"
                );
            }
            save_app_screenshot(&mut h, "ux-shell-find-1024.png");
            h.send(Msg::Dock(crate::msg::DockMsg::CloseRequested(
                crate::shell::dock::FIND_ID.to_owned(),
            )));
            let problems_panel = h.app().problems_panel;
            h.ui().activate_panel(problems_panel);
            let _ = h.render();
            assert_eq!(
                h.ui().dock_layout(dock).expect("layout").sizes.bottom,
                bottom_before,
                "returning to Problems restores its height instead of keeping Find's taller dock"
            );
        }
        drop(h);
        drop(hooks);
    }
}

#[test]
fn r5_problems_one_row_per_map_leading_messages_and_status_full_text() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r5-problems", 1024, 768)
    else {
        eprintln!("skipping r5_problems_one_row_per_map: test data is missing");
        return;
    };
    let view = h.app().problem_state.view.clone();
    let map_key = |location: &Location| match location {
        Location::Map { key, .. } => Some(key.clone()),
        _ => None,
    };

    // Every off-map chest finding of one map sits in one row instead of one
    // row per coordinate and duplicate record.
    let mut chest_rows: Vec<(Key, usize)> = Vec::new();
    for row in view
        .iter()
        .filter(|row| row.problem.code == eostudio_core::validate::CHEST_OFF_MAP)
    {
        let key = map_key(&row.problem.location).expect("map location");
        assert!(
            !chest_rows.iter().any(|(seen, _)| seen == &key),
            "one Problems row per map for off-map item spawns: {key:?}"
        );
        assert!(
            row.count >= 4,
            "the grouped row keeps every off-map chest on {}: count {}",
            key.as_str(),
            row.count
        );
        chest_rows.push((key, row.count));
    }
    assert_eq!(
        chest_rows.len(),
        2,
        "the two maps with off-map chests have one row each: {chest_rows:?}"
    );

    // Long message kinds lead with the part the user needs; the rest is in
    // the row tooltip and the status bar.
    let raw_number = view
        .iter()
        .find(|row| row.problem.code == "raw-number")
        .expect("raw number row");
    assert!(
        raw_number.message.starts_with("Choose a named reference"),
        "raw number message leads with the action: {:?}",
        raw_number.message
    );
    let help_tag = view
        .iter()
        .find(|row| {
            row.problem.code == eostudio_core::validate::HELP_UNKNOWN_TAG
                && row.message.contains("noicon")
        })
        .expect("help tag argument row");
    assert!(
        help_tag.message.starts_with("Help tag <")
            && help_tag.message.contains("should use noicon"),
        "help tag message leads with the tag and expected word: {:?}",
        help_tag.message
    );
    let drop = view
        .iter()
        .find(|row| row.problem.code == eostudio_core::validate::UNREACHABLE_DROP)
        .expect("unreachable drop row");
    assert!(
        drop.message.starts_with("Drops at "),
        "cut drop message leads with the effective chance: {:?}",
        drop.message
    );

    // Selecting a row shows its full text in the status bar.
    let list = h.app().problems_list;
    let raw_index = view
        .iter()
        .position(|row| row.problem.code == "raw-number")
        .expect("raw number index");
    let raw_row = view[raw_index].clone();
    h.ui()[list].select(Some(raw_index));
    h.send(Msg::Problems(ProblemsMsg::SelectionChanged));
    let _ = h.render();
    let status = status_message_text(&mut h);
    let expected = format!("{} \u{2014} {}", raw_row.location, raw_row.message);
    assert_eq!(
        status, expected,
        "selected Problems row shows its full location and message in the status bar"
    );
    let _ = list;
}

#[test]
fn ux_shell_problems_grouping_plain_messages_and_navigation() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_shell_problems_grouping_plain_messages: test data is missing");
        return;
    };
    let temp = TempDir::new("ux-shell-problems");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    let view = h.app().problem_state.view.clone();
    let raw = h.app().problem_state.all().to_vec();
    assert_eq!(
        view.iter().map(|row| row.count).sum::<usize>(),
        raw.len(),
        "grouping keeps every validation finding"
    );
    let list = h.app().problems_list;
    assert_eq!(h.ui()[list].len(), view.len());
    for row in view.iter() {
        assert!(!row.message.is_empty());
        assert!(
            !row.message.contains('`'),
            "no raw backticks in Problems messages: {}",
            row.message
        );
        assert!(
            !row.message.contains("..="),
            "ranges read with an en dash, not ..=: {}",
            row.message
        );
        assert!(
            row.message
                .chars()
                .next()
                .is_some_and(|ch| !ch.is_lowercase()),
            "messages start with a capital letter or number: {}",
            row.message
        );
        if row.count > 1 {
            assert!(
                row.location.contains("places"),
                "grouped rows show their count: {}",
                row.location
            );
            assert_eq!(row.places.len(), row.count);
        }
    }
    let grouped_index = view
        .iter()
        .position(|row| {
            row.problem.code == "warp-target-off-map"
                && row.count > 1
                && matches!(
                    &row.problem.location,
                    Location::Map { key, .. } if key.as_str() == "castle_maze"
                )
        })
        .expect("the Castle maze warp duplicates are grouped");
    let grouped = view[grouped_index].clone();
    let raw_same: Vec<&Problem> = raw
        .iter()
        .filter(|problem| {
            problem.code == grouped.problem.code
                && matches!(
                    &problem.location,
                    Location::Map { key, .. } if key.as_str() == "castle_maze"
                )
        })
        .collect();
    assert_eq!(
        raw_same.len(),
        grouped.count,
        "one row replaces all of the repeated findings"
    );
    assert!(
        grouped.count >= 2,
        "the sample has several repeated warp diagnostics"
    );
    assert!(
        grouped.location.starts_with("Castle maze"),
        "location uses the map name: {}",
        grouped.location
    );
    assert!(
        grouped.message.contains("Castle maze"),
        "message uses the map name, not the raw key: {}",
        grouped.message
    );
    assert!(
        grouped.message.contains('\u{2013}'),
        "message formats bounds with an en dash: {}",
        grouped.message
    );
    assert!(
        !grouped.message.contains("castle_maze"),
        "raw key is gone: {}",
        grouped.message
    );

    // Double-click/Enter activation still opens the map at the first problem tile.
    let Location::Map {
        key: map_key,
        x: Some(x),
        y: Some(y),
        ..
    } = &grouped.problem.location
    else {
        panic!("grouped warp problem has a map location");
    };
    h.send(Msg::Problems(ProblemsMsg::Activate(grouped_index)));
    let _ = h.render();
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Map(map_key.clone()))
        .expect("activating a grouped row opens its map");
    let map_state = document.map.as_ref().expect("map document state");
    assert_eq!(
        map_state.highlight,
        Some((*x, *y)),
        "the first grouped place is highlighted on the map"
    );

    // Copy message copies the natural message shown in the panel.
    h.send(Msg::Problems(ProblemsMsg::ContextAction {
        row: grouped_index,
        action: ProblemAction::CopyMessage,
    }));
    assert_eq!(h.clipboard(), grouped.message);
}

#[test]
fn ux_shell_welcome_actions_missing_recent_remove_and_placeholder() {
    let temp = TempDir::new("ux-shell-welcome");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("harbor_project");
    fs::create_dir_all(&config).expect("create config dir");
    let mut project = Project::from_preset("0.3.x", "Harbor World").expect("create preset");
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let missing = temp.path.join("gone_project");
    seed_recent_settings(
        &config,
        &[
            missing.to_string_lossy().into_owned(),
            project_dir.to_string_lossy().into_owned(),
        ],
    );
    let _hooks = TestHooks::set(Some(config.clone()), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let _ = h.render();
    assert!(h.app().welcome_panel.is_some());

    // The three start actions exist, are enabled and carry icons.
    let buttons: Vec<Handle<Button<Msg>>> = h.widgets::<Button<Msg>>();
    let mut visible_buttons: Vec<String> = Vec::new();
    for button in &buttons {
        if h.ui()[*button].is_enabled() {
            visible_buttons.push(h.ui()[*button].caption().replace('&', ""));
        }
    }
    for expected in [
        "New Project\u{2026}",
        "Open Project\u{2026}",
        "Import\u{2026}",
    ] {
        assert!(
            visible_buttons.iter().any(|caption| caption == expected),
            "start page has {expected}: {visible_buttons:?}"
        );
    }
    for button in &buttons {
        let caption = h.ui()[*button].caption().replace('&', "");
        if matches!(
            caption.as_str(),
            "New Project\u{2026}" | "Open Project\u{2026}" | "Import\u{2026}"
        ) {
            let hint = h.ui()[*button].hint_text().to_owned();
            assert!(
                hint.contains("project") || hint.contains("Import") || hint.contains("server"),
                "start action has a plain tooltip: {hint:?}"
            );
        }
    }

    // Recent list shows the project name and path, and greys the missing entry.
    let links: Vec<Handle<bevel::LinkLabel<Msg>>> = h.widgets::<bevel::LinkLabel<Msg>>();
    let project_link = links
        .iter()
        .copied()
        .find(|link| h.ui()[*link].caption().contains("Harbor World"))
        .expect("recent link shows the project name");
    assert!(h.ui()[project_link].is_enabled());
    assert!(h.ui()[project_link].caption().contains("harbor_project"));
    let missing_link = links
        .iter()
        .copied()
        .find(|link| h.ui()[*link].caption().contains("gone_project"))
        .expect("missing recent is listed");
    assert!(!h.ui()[missing_link].is_enabled());
    assert!(h.ui()[missing_link].caption().contains("(missing)"));
    let remove_link = links
        .iter()
        .copied()
        .find(|link| h.ui()[*link].caption() == "Remove")
        .expect("missing recent has a Remove link");
    h.click_widget(remove_link);
    let _ = h.render();
    let loaded = Settings::load();
    assert!(
        !loaded
            .recent_projects
            .iter()
            .any(|entry| entry.contains("gone_project")),
        "Remove drops the missing recent project"
    );
    let links_after: Vec<String> = h
        .widgets::<bevel::LinkLabel<Msg>>()
        .iter()
        .map(|link| h.ui()[*link].caption().to_owned())
        .collect();
    assert!(
        !links_after
            .iter()
            .any(|caption| caption.contains("gone_project")),
        "the refreshed start page no longer lists it: {links_after:?}"
    );

    // Opening the real recent project shows the calm empty-workspace placeholder.
    let recent_link = h
        .widgets::<bevel::LinkLabel<Msg>>()
        .into_iter()
        .find(|link| h.ui()[*link].caption().contains("Harbor World"))
        .expect("project recent link");
    h.click_widget(recent_link);
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project did not open");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    assert!(h.app().welcome_panel.is_none());
    assert!(
        h.app().empty_panel.is_some(),
        "placeholder shows with no documents"
    );
}

#[test]
fn recent_projects_use_windows_paths_and_deduplicate_case_and_slashes() {
    // Verbatim prefixes, UNC paths and mixed separators display cleanly.
    assert_eq!(
        crate::display::display_path(r"\\?\C:\Users\Ana\harbor_project"),
        r"C:\Users\Ana\harbor_project"
    );
    assert_eq!(
        crate::display::display_path(r"\\?\C:\Users\Ana\harbor_project\"),
        r"C:\Users\Ana\harbor_project"
    );
    assert_eq!(
        crate::display::display_path(r"\\?\UNC\fileserver\share\harbor_project"),
        r"\\fileserver\share\harbor_project"
    );
    assert_eq!(
        crate::display::display_path(r"C:/Users/Ana/harbor_project"),
        r"C:\Users\Ana\harbor_project"
    );
    assert_eq!(
        crate::display::recent_project_name(r"C:\Users\Ana\harbor_project\"),
        "harbor_project"
    );
    let missing = crate::display::recent_project_caption(r"\\?\C:\Users\Ana\gone_project");
    assert!(missing.contains("gone_project"), "{missing}");
    assert!(missing.contains("(missing)"), "{missing}");
    assert!(!missing.contains(r"\\?\"), "{missing}");
    assert_eq!(
        crate::display::recent_project_tooltip(r"\\?\C:\Users\Ana\gone_project"),
        "C:\\Users\\Ana\\gone_project \u{2014} not found"
    );
    let long = format!(
        r"C:\Users\Ana\{}\harbor_project",
        "very_long_folder_name_".repeat(4)
    );
    let shortened = crate::display::recent_project_caption(&long);
    assert!(shortened.contains("harbor_project"), "{shortened}");
    assert!(
        shortened.contains(r"C:\"),
        "keeps the drive root: {shortened}"
    );
    assert!(shortened.contains('\u{2026}'), "{shortened}");

    // Windows comparison ignores letter case and separator style.
    assert_eq!(
        Settings::recent_key(r"C:\Users\Ana\Harbor"),
        Settings::recent_key(r"c:/users/ana/harbor/")
    );
    let mut settings = Settings::default();
    settings.add_recent(r"C:\Users\Ana\Harbor");
    settings.add_recent(r"c:/users/ana/harbor/");
    assert_eq!(settings.recent_projects.len(), 1);
    assert_eq!(
        Settings::recent_key(&settings.recent_projects[0]),
        Settings::recent_key(r"C:\Users\Ana\Harbor")
    );

    // Existing settings duplicates collapse on load, and removing by any
    // spelling drops every equivalent entry.
    let temp = TempDir::new("recent-windows");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let seeded = Settings {
        recent_projects: vec![
            r"C:\Users\Ana\Harbor".to_owned(),
            "c:/users/ana/harbor/".to_owned(),
            r"C:\Users\Ana\Gone\".to_owned(),
            "c:/users/ana/gone".to_owned(),
        ],
        ..Settings::default()
    };
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&seeded).expect("serialize settings"),
    )
    .expect("seed settings");
    let _hooks = TestHooks::set(Some(config), None);
    let mut loaded = Settings::load();
    assert_eq!(
        loaded.recent_projects.len(),
        2,
        "{:?}",
        loaded.recent_projects
    );
    assert!(loaded.remove_recent(r"c:\users\ana\GONE\"));
    assert_eq!(
        loaded.recent_projects,
        vec![r"C:\Users\Ana\Harbor".to_owned()]
    );
    assert!(loaded.remove_recent(r"C:/USERS/ANA/HARBOR"));
    assert!(loaded.recent_projects.is_empty());

    // Real project folders deduplicate trailing separators and `.` spellings
    // and show the manifest name and path in the caption and tooltip.
    let project_dir = temp.path.join("Harbor World");
    fs::create_dir_all(&project_dir).expect("project dir");
    fs::write(
        project_dir.join("eostudio.toml"),
        "name = \"Harbor World\"\n",
    )
    .expect("manifest");
    let project_path = project_dir.to_string_lossy().into_owned();
    let mut settings = Settings::default();
    settings.add_recent(&project_path);
    settings.add_recent(&format!("{project_path}/."));
    assert_eq!(settings.recent_projects.len(), 1);
    assert_eq!(
        Settings::recent_key(&settings.recent_projects[0]),
        Settings::recent_key(&project_path)
    );
    let caption = crate::display::recent_project_caption(&project_path);
    assert!(caption.contains("Harbor World"), "{caption}");
    assert_eq!(
        crate::display::recent_project_tooltip(&project_path),
        crate::display::display_path(&project_path)
    );
}

#[test]
fn ux_shell_about_help_shortcuts_and_dirty_caption() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_shell_about_help_shortcuts: test data is missing");
        return;
    };
    let temp = TempDir::new("ux-shell-menus");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();

    // About has the app icon, version, description, licence and credits.
    h.send(Msg::Help(HelpMsg::About));
    let _ = h.render();
    let _ = h.render();
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|text| text == &format!("EO Studio {}", env!("CARGO_PKG_VERSION")))
    );
    assert!(labels.iter().any(|text| text.starts_with("Version ")));
    assert!(
        labels.iter().any(|text| text == "License: MIT"),
        "the About dialog names the MIT license plainly: {labels:?}"
    );
    assert!(
        !labels.iter().any(|text| text.contains("LICENSE")),
        "the About dialog does not point at a file the user cannot open"
    );
    assert!(labels.iter().any(|text| text.contains("bevel UI toolkit")));
    assert!(labels.iter().any(|text| text.contains("Endless Online")));
    assert!(h.find::<Button<Msg>>("OK").is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.find::<Button<Msg>>("OK").is_none(), "Esc closes About");

    // F1 opens the Help summary; Esc closes it.
    h.press_key(InputKey::F(1), Modifiers::NONE);
    let _ = h.render();
    let labels: Vec<String> = h
        .widgets::<Label>()
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect();
    assert!(labels.iter().any(|text| text == "Keyboard Shortcuts"));
    assert!(labels.iter().any(|text| text.contains("Ctrl+Tab")));
    assert!(h.find::<Button<Msg>>("Close").is_some());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.find::<Button<Msg>>("Close").is_none(), "Esc closes Help");

    // Ctrl+Shift+S saves the project (File > Save All).
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let item_key = project
        .tables
        .get("items")
        .and_then(|items| items.keys().next().cloned())
        .expect("an item");
    let doc = m47_v1_open_record(&mut h, "items", &item_key);
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Gold UX".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let form = h.app().form;
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        caption.ends_with(" *"),
        "window title marks unsaved changes: {caption}"
    );
    // Closing the project with unsaved edits asks first; Cancel keeps everything.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("&Save")
            .or_else(|| h.find::<Button<Msg>>("Save"))
            .is_some(),
        "closing a dirty project asks whether to save"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().open.is_some(), "Cancel keeps the project open");
    assert!(h.app().documents.iter().any(|open| open.key == doc));
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    let _ = h.render();
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "saving clears the window title dirty marker: {caption}"
    );
    // Ctrl+Shift+S saves the whole project too.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Gold UX 2".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    assert!(
        h.ui().form_caption(form).expect("caption").ends_with(" *"),
        "second edit dirties the title again"
    );
    h.press_key(
        InputKey::Char('s'),
        Modifiers {
            shift: true,
            ..Modifiers::CTRL
        },
    );
    let _ = h.render();
    assert!(
        !h.ui().form_caption(form).expect("caption").ends_with(" *"),
        "Ctrl+Shift+S saves all"
    );
    assert!(
        project
            .tables
            .get("items")
            .and_then(|items| items.get(&item_key))
            .is_some(),
        "project handle remains valid"
    );

    // Ctrl+W closes the active document and brings the placeholder back.
    h.press_key(InputKey::Char('w'), Modifiers::CTRL);
    let _ = h.render();
    assert!(
        h.app().documents.is_empty(),
        "Ctrl+W closes the active document"
    );
    assert!(h.app().empty_panel.is_some());

    // Ctrl+N, Ctrl+O and Ctrl+W in the File menu: with no project the first two
    // open their dialogs; Close Document is disabled when nothing is open.
    h.press_key(InputKey::Char('f'), Modifiers::ALT);
    let file_items = h.menu_items();
    assert!(
        file_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").starts_with("New Project"))
    );
    assert!(
        file_items
            .iter()
            .any(|(caption, _)| caption.replace('&', "").starts_with("Open Project"))
    );
    assert!(
        file_items
            .iter()
            .any(|(caption, enabled)| caption.replace('&', "") == "Close Document" && !*enabled),
        "Close Document is disabled without an open document: {file_items:?}"
    );
    m47_v1_close_menus(&mut h);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.press_key(InputKey::Char('w'), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.app().documents.is_empty());

    // With no project open, Ctrl+O and Ctrl+N open their dialogs.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.app().open.is_none());
    h.press_key(InputKey::Char('o'), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.app().open_dialog, "Ctrl+O opens Open Project");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(!h.app().open_dialog);
    h.press_key(InputKey::Char('n'), Modifiers::CTRL);
    let _ = h.render();
    assert!(
        h.app().new_project_dialog.is_some(),
        "Ctrl+N opens New Project when no project is open"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn ux_shell_header_strips_use_plain_language() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_shell_header_strips: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_shell_header_strips: client test data is missing");
        return;
    };
    let temp = TempDir::new("ux-shell-headers");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();

    // Client strings: plain details, no "encoding plain · trailing newline".
    let strings_key = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(strings_key.clone())));
    let _ = h.render();
    let info = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == strings_key)
        .and_then(|document| document.strings.as_ref())
        .map(|doc| doc.info)
        .expect("strings document");
    let detail = h.ui()[info].caption().to_owned();
    assert_eq!(
        detail, "Text lines \u{00b7} 28 lines",
        "plain text-line detail without encoding jargon: {detail}"
    );
    assert!(
        !detail.contains("encoding")
            && !detail.contains("trailing newline")
            && !detail.to_lowercase().contains("plain text"),
        "internal jargon is gone: {detail}"
    );
    save_app_screenshot(&mut h, "ux-shell-strings-1024.png");

    // Help page: bold title plus a plain subtitle.
    let help_file = project
        .client_files
        .keys()
        .find(|file| file.starts_with("help/") && file.ends_with(".txt") && !file.contains("_meta"))
        .cloned()
        .expect("a help page");
    let help_key = DocKey::Text(help_file);
    h.send(Msg::Document(DocumentMsg::Open(help_key.clone())));
    let _ = h.render();
    let (help_title, help_info) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == help_key)
        .and_then(|document| document.help.as_ref())
        .map(|help| (help.title_label, help.info))
        .expect("help document");
    assert!(!h.ui()[help_title].caption().is_empty());
    let detail = h.ui()[help_info].caption().to_owned();
    assert!(
        detail.contains("preview matches the game window"),
        "help header explains the editor in plain words: {detail}"
    );
    assert!(
        !detail.contains("EHF source and 0.3.29K"),
        "help header drops internal jargon: {detail}"
    );
    save_app_screenshot(&mut h, "ux-shell-help-page-1024.png");

    // Quest editor: bold title and plain format detail.
    if let Some(key) = project.quests.keys().next().cloned() {
        let doc_key = DocKey::Quest(key);
        h.send(Msg::Document(DocumentMsg::Open(doc_key.clone())));
        let _ = h.render();
        let (quest_title, quest_edit, quest_dialect) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc_key)
            .and_then(|document| document.quest.as_ref())
            .map(|quest| (quest.title_label, quest.title_edit, quest.dialect_label))
            .expect("quest document");
        assert_eq!(h.ui()[quest_title].caption(), "Title:");
        assert!(!h.ui()[quest_edit].text().is_empty());
        let detail = h.ui()[quest_dialect].caption().to_owned();
        assert!(
            detail.contains("quest format"),
            "quest header spells out the format: {detail}"
        );
        save_app_screenshot(&mut h, "ux-shell-quest-1024.png");
    }
}

fn fb5_tree_label_point(h: &mut Harness<App>, target: bevel::NodeId) -> Option<Point> {
    let tree = h.app().project_tree;
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        // Start on the label, past the hierarchy line and row icon.
        for x in (45..rect.width.saturating_sub(4)).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

fn fb5_tree_record_point(h: &mut Harness<App>, node_key: &str) -> Point {
    let tree = h.app().project_tree;
    let node = h.ui()[tree]
        .find(node_key)
        .unwrap_or_else(|| panic!("tree node {node_key} is built"));
    fb5_tree_label_point(h, node).unwrap_or_else(|| panic!("tree node {node_key} is visible"))
}

fn fb5_wait_project(h: &mut Harness<App>, path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !(h.app().open.as_ref().is_some_and(|open| open.path == path)
        && h.app().pending_load.is_none())
    {
        assert!(Instant::now() < deadline, "project did not finish loading");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    let _ = h.render();
}

#[test]
fn preview_tabs_replace_promote_on_double_click_and_edit_persist() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping preview_tabs_replace_promote_on_double_click_and_edit_persist: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("fb5-preview-tabs");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1200, 800).expect("a GPU adapter");
    fb5_wait_project(&mut h, &project_dir);

    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("Items section");
    h.send(Msg::Tree(TreeMsg::Expand(items_root)));
    let _ = h.render();
    let tree = h.app().project_tree;
    let items_root = h.ui()[tree].find("table:items").expect("Items section");
    let children = h.ui()[tree]
        .children(items_root)
        .expect("expanded Items rows")
        .to_vec();
    assert!(children.len() >= 3, "at least three item rows");
    let node_keys: Vec<String> = children
        .iter()
        .take(3)
        .map(|node| h.ui()[tree].key(*node).expect("row key").to_owned())
        .collect();
    let doc_key = |node_key: &str| -> DocKey {
        let key = node_key
            .strip_prefix("record:items:")
            .expect("record node key");
        DocKey::Record {
            table: "items".to_owned(),
            key: Key::new(key).expect("valid item key"),
        }
    };
    let doc1 = doc_key(&node_keys[0]);
    let doc2 = doc_key(&node_keys[1]);
    let doc3 = doc_key(&node_keys[2]);
    let host = h.app().dock;

    // A single click opens a preview tab (italic title and preview flag).
    let point1 = fb5_tree_record_point(&mut h, &node_keys[0]);
    h.click(point1);
    let _ = h.render();
    assert_eq!(h.app().documents.len(), 1);
    assert_eq!(h.app().documents[0].key, doc1);
    assert!(h.app().documents[0].preview, "single click opens a preview");
    let panel1 = h.app().documents[0].panel;
    let id1 = doc1.panel_id();
    let id2 = doc2.panel_id();
    assert!(h.ui()[panel1].is_preview());
    assert_eq!(h.ui()[host].is_panel_preview(&id1), Some(true));
    save_app_screenshot(&mut h, "fb5-shell-preview-tab.png");

    // A single click on another record replaces the preview: at most one preview tab.
    let point2 = fb5_tree_record_point(&mut h, &node_keys[1]);
    h.click(point2);
    let _ = h.render();
    assert_eq!(h.app().documents.len(), 1);
    assert_eq!(h.app().documents[0].key, doc2);
    assert!(h.app().documents[0].preview);
    assert_eq!(
        h.ui()[host].document_order(),
        vec![id2.as_str()],
        "the replaced preview tab is gone, not hidden"
    );

    // Double-clicking a Project tree row opens/promotes it as a persistent tab.
    h.double_click(point1);
    let _ = h.render();
    assert_eq!(h.app().documents.len(), 1);
    assert_eq!(h.app().documents[0].key, doc1);
    assert!(!h.app().documents[0].preview, "double click persists");
    let panel1 = h.app().documents[0].panel;
    assert!(!h.ui()[panel1].is_preview());
    assert_eq!(h.ui()[host].is_panel_preview(&id1), Some(false));

    // A preview opens beside the persistent tab...
    h.click(point2);
    let _ = h.render();
    assert_eq!(h.app().documents.len(), 2);
    let preview_doc = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc2)
        .expect("preview document");
    assert!(preview_doc.preview);
    save_app_screenshot(&mut h, "fb5-shell-preview-tab-mix.png");

    // ...and double-clicking its tab title promotes it to persistent.
    let host_rect = h.widget_rect(host).expect("dock host laid out");
    let tab = h.ui()[host].tab_rect(&id2).expect("preview document tab");
    let tab_title = Point::new(
        host_rect.x + tab.x + (tab.width / 2).max(8),
        host_rect.y + tab.y + tab.height / 2,
    );
    h.double_click(tab_title);
    let _ = h.render();
    assert!(
        h.app().documents.iter().all(|document| !document.preview),
        "double-clicking the preview tab title promotes it"
    );
    assert_eq!(h.ui()[host].is_panel_preview(&id2), Some(false));

    // A new preview opens beside persistent tabs, but is not saved in the workspace.
    let point3 = fb5_tree_record_point(&mut h, &node_keys[2]);
    h.click(point3);
    let _ = h.render();
    assert_eq!(h.app().documents.len(), 3);
    let doc3_state = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc3)
        .expect("third preview document");
    assert!(doc3_state.preview);
    let id3 = doc3.panel_id();

    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.app().open.is_none());
    let saved = Settings::load();
    let workspace = saved.workspace_for(&Settings::project_key(&project_dir));
    let saved_docs: Vec<&str> = workspace.documents.iter().map(String::as_str).collect();
    assert_eq!(
        workspace.documents.len(),
        2,
        "only persistent tabs are saved"
    );
    assert!(saved_docs.contains(&crate::documents::encode_document_key(&doc1).as_str()));
    assert!(saved_docs.contains(&crate::documents::encode_document_key(&doc2).as_str()));
    assert!(!saved_docs.contains(&crate::documents::encode_document_key(&doc3).as_str()));

    // Reopen: persistent tabs return, the transient preview does not.
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    fb5_wait_project(&mut h, &project_dir);
    assert_eq!(h.app().documents.len(), 2);
    assert!(h.app().documents.iter().all(|document| !document.preview));
    assert_eq!(
        h.app()
            .documents
            .iter()
            .map(|document| document.key.clone())
            .collect::<Vec<_>>(),
        vec![doc1.clone(), doc2.clone()]
    );

    // Re-open the third item as a preview and edit it: the edit persists the tab at once.
    let tree = h.app().project_tree;
    if let Some(items) = h.ui()[tree].find("table:items") {
        h.send(Msg::Tree(TreeMsg::Expand(items)));
        let _ = h.render();
    }
    let point3 = fb5_tree_record_point(&mut h, &node_keys[2]);
    h.click(point3);
    let _ = h.render();
    assert_eq!(h.app().documents.len(), 3);
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == doc3)
            .is_some_and(|document| document.preview)
    );
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc3.clone(),
        path: FieldPath::new("name"),
        value: "Edited Preview Item".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    let edited = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc3)
        .expect("edited preview document");
    assert!(edited.dirty);
    assert!(!edited.preview, "an edit promotes the preview immediately");
    assert_eq!(h.ui()[host].is_panel_preview(&id3), Some(false));
}

#[test]
fn command_palette_filters_fuzzy_and_runs_add_shop() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping command_palette_filters_fuzzy_and_runs_add_shop: test data is missing");
        return;
    };
    let temp = TempDir::new("fb5-command-palette");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    import_test_project(&server, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1200, 800).expect("a GPU adapter");
    fb5_wait_project(&mut h, &project_dir);

    let shops_before: BTreeSet<String> = h
        .app()
        .open
        .as_ref()
        .and_then(|open| open.project.tables.get("shops"))
        .map(|shops| shops.keys().map(|key| key.as_str().to_owned()).collect())
        .unwrap_or_default();
    let shop_count = shops_before.len();

    // Ctrl+P opens the unified picker in palette mode: commands first plus
    // records, maps, files, schemas and settings.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.app().search_state.open, "Ctrl+P opens the picker");
    let picker = h.app().search_state.pick;
    assert!(h.ui()[picker].is_open(), "the pick list popup is open");
    assert_eq!(h.ui()[picker].filter(), "");
    assert_eq!(
        h.app().search_state.mode,
        crate::shell::search::SearchMode::Palette
    );
    let labels: Vec<String> = h
        .app()
        .search_state
        .entries
        .iter()
        .filter(|entry| matches!(entry.group, crate::shell::search::SearchGroup::Commands))
        .map(|entry| entry.text.clone())
        .collect();
    for expected in [
        "Add Item",
        "Add NPC",
        "Add Spell",
        "Add Class",
        "Add Shop",
        "Add Inn",
        "Add Skill Master",
        "Add Map",
        "Add Quest",
        "Open Formulas",
        "Open Items Schema",
        "Import\u{2026}",
        "Export Vanilla Server\u{2026}",
        "Export Deep (EoPub serv_*.epf)\u{2026}",
    ] {
        assert!(
            labels.iter().any(|label| label == expected),
            "palette is missing {expected:?}: {labels:?}"
        );
    }
    assert!(
        !labels.iter().any(|label| label.contains("Simulator")),
        "the removed combat simulator is not offered: {labels:?}"
    );
    assert!(
        !labels.iter().any(|label| label.starts_with('/')),
        "recent projects show a display caption, not a raw path: {labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|label| label == "Command Palette\u{2026}"),
        "the palette does not offer itself: {labels:?}"
    );
    let save = h
        .app()
        .search_state
        .entries
        .iter()
        .find(|entry| entry.text == "Save")
        .expect("Save command is offered with a project open");
    assert_eq!(
        save.detail,
        bevel::Shortcut::command('s').to_string(),
        "the command entry shows its shortcut"
    );

    // Arrow keys move the selection and Esc closes the palette.
    let first = h.ui()[picker].selected().expect("a selected command row");
    assert!(
        h.app()
            .search_state
            .entry_at_row(first)
            .is_some_and(|index| h.app().search_state.entries[index].text == "New Project\u{2026}"),
        "first command row is selected: {first}"
    );
    h.press_key(InputKey::Down, Modifiers::NONE);
    let _ = h.render();
    let second = h.ui()[picker].selected().expect("second command row");
    assert_ne!(second, first);
    h.press_key(InputKey::Up, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(h.ui()[picker].selected(), Some(first));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(!h.app().search_state.open);
    assert!(!h.ui()[picker].is_open());
    assert!(h.app().documents.is_empty());

    // Filtering "add shop" ranks Add Shop first; Enter runs it and creates a shop.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    h.type_text("add shop");
    let _ = h.render();
    assert_eq!(h.app().search_state.filter, "add shop");
    assert_eq!(h.ui()[picker].filter(), "add shop");
    let shown = h.app().search_state.shown.clone();
    assert_eq!(shown.len(), 1, "only Add Shop matches 'add shop'");
    let top = &h.app().search_state.entries[shown[0]];
    assert_eq!(top.text, "Add Shop");
    let selected_row = h.ui()[picker].selected().expect("the match is selected");
    assert_eq!(
        h.app()
            .search_state
            .entry_at_row(selected_row)
            .map(|i| &h.app().search_state.entries[i].text),
        Some(&"Add Shop".to_owned())
    );
    save_app_screenshot(&mut h, "fb5-shell-command-palette.png");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(!h.app().search_state.open);
    assert!(!h.ui()[picker].is_open());

    let open = h.app().open.as_ref().expect("project still open");
    let shops = open.project.tables.get("shops").expect("shops table");
    assert_eq!(shops.len(), shop_count + 1, "Add Shop created a record");
    let new_key = shops
        .keys()
        .find(|key| !shops_before.contains(key.as_str()))
        .cloned()
        .expect("new shop key");
    let expected_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: new_key,
    };
    let document = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == expected_doc)
        .expect("Add Shop opened the new shop editor");
    assert!(
        !document.preview,
        "a palette command opens a persistent document"
    );
    let host = h.app().dock;
    assert_eq!(
        h.ui()[host].is_panel_preview(&expected_doc.panel_id()),
        Some(false)
    );

    // Reopening with an empty query puts the recently used command first.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    let first = h.ui()[picker].selected().expect("a recent row is selected");
    let recent_entry = h
        .app()
        .search_state
        .entry_at_row(first)
        .expect("the recent row is an entry");
    assert_eq!(
        h.app().search_state.entries[recent_entry].text,
        "Add Shop",
        "the recently used command is first"
    );
    assert!(matches!(
        h.app().search_state.rows.first(),
        Some(crate::shell::search::SearchRow::Heading(title)) if title == "Recent"
    ));
}

// ---------------------------------------------------------------------------
// W4: unified search picker, refresh on edits, Problems navigation and states
// ---------------------------------------------------------------------------

fn w4_wait_project(h: &mut Harness<App>) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
}

#[test]
fn w4_unified_search_covers_all_kinds_modes_and_restores_focus() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("w4-search-modes") else {
        eprintln!(
            "skipping w4_unified_search_covers_all_kinds_modes_and_restores_focus: test data is missing"
        );
        return;
    };
    let filter = h.app().tree.filter_edit();
    h.ui().focus(filter);
    let _ = h.render();
    assert!(h.has_focus(filter));

    // Ctrl+P opens palette mode: commands first plus every other searchable kind.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().search_state.open, "Ctrl+P opens the unified picker");
    assert_eq!(
        h.app().search_state.mode,
        crate::shell::search::SearchMode::Palette
    );
    let pick = h.app().search_state.pick;
    assert_eq!(
        h.accessible(pick).map(|accessible| accessible.name),
        Some("Command palette".to_owned()),
        "the picker popup has an accessible name"
    );
    {
        let entries = &h.app().search_state.entries;
        for table in [
            "items",
            "npcs",
            "spells",
            "classes",
            "shops",
            "inns",
            "skill_masters",
        ] {
            assert!(
                entries.iter().any(|entry| matches!(
                    &entry.group,
                    crate::shell::search::SearchGroup::Table(name) if name == table
                )),
                "search covers records of table {table}"
            );
        }
        for expected in [
            "maps",
            "quests",
            "graphics libraries",
            "graphics entries",
            "client strings",
            "help pages",
            "formulas",
            "schemas",
            "settings",
            "commands",
        ] {
            let found = match expected {
                "maps" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::Maps)),
                "quests" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::Quests)),
                "graphics libraries" => entries.iter().any(|e| {
                    matches!(
                        e.group,
                        crate::shell::search::SearchGroup::GraphicsLibraries
                    )
                }),
                "graphics entries" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::GraphicsEntries)),
                "client strings" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::ClientStrings)),
                "help pages" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::HelpPages)),
                "formulas" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::Formulas)),
                "schemas" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::Schemas)),
                "settings" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::Settings)),
                "commands" => entries
                    .iter()
                    .any(|e| matches!(e.group, crate::shell::search::SearchGroup::Commands)),
                _ => false,
            };
            assert!(found, "search covers {expected}");
        }
        assert!(matches!(
            h.app().search_state.rows.first(),
            Some(crate::shell::search::SearchRow::Heading(title)) if title == "Commands"
        ));
    }
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(!h.app().search_state.open);
    assert!(
        h.has_focus(filter),
        "Esc returns focus to the control that opened the picker"
    );

    // A leading > keeps only commands.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    h.type_text(">add");
    let _ = h.render();
    assert!(!h.app().search_state.shown.is_empty());
    assert!(
        h.app().search_state.shown.iter().all(|&index| matches!(
            h.app().search_state.entries[index].group,
            crate::shell::search::SearchGroup::Commands
        )),
        "the > prefix restricts results to commands"
    );
    assert!(
        h.app()
            .search_state
            .shown
            .iter()
            .any(|&index| { h.app().search_state.entries[index].text == "Add Shop" })
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Ctrl+, opens record/map-first navigate mode; both share the same picker.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    let _ = h.render();
    assert_eq!(
        h.app().search_state.mode,
        crate::shell::search::SearchMode::Navigate
    );
    assert_eq!(
        h.accessible(pick).map(|accessible| accessible.name),
        Some("Go to anything".to_owned())
    );
    let rows = h.app().search_state.rows.clone();
    let heading = |title: &str| {
        rows.iter().position(
            |row| matches!(row, crate::shell::search::SearchRow::Heading(name) if name == title),
        )
    };
    assert_eq!(
        rows.first(),
        Some(&crate::shell::search::SearchRow::Heading(
            "Items".to_owned()
        )),
        "Ctrl+, starts with records"
    );
    assert!(
        heading("Maps").unwrap() < heading("Commands").unwrap(),
        "records and maps come before commands in Go to"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.has_focus(filter));

    // Pick a uniquely named item, then its recent entry is first on an empty query.
    let item = {
        let entries = &h.app().search_state.project_entries;
        let mut unique: Vec<_> = entries
            .iter()
            .filter(|entry| matches!(&entry.group, crate::shell::search::SearchGroup::Table(table) if table == "items"))
            .collect();
        unique.sort_by_key(|entry| entry.text.clone());
        unique
            .into_iter()
            .find(|entry| {
                entries
                    .iter()
                    .filter(|other| other.lower_name == entry.lower_name)
                    .count()
                    == 1
            })
            .map(|entry| (entry.text.clone(), entry.doc.clone().expect("record doc")))
            .expect("a uniquely named item")
    };
    let (item_name, item_doc) = item;
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    let _ = h.render();
    h.type_text(&item_name);
    let _ = h.render();
    let selected_row = h.ui()[pick].selected().expect("a selected result");
    let selected_index = h
        .app()
        .search_state
        .entry_at_row(selected_row)
        .expect("selected entry row");
    assert_eq!(
        h.app().search_state.entries[selected_index].doc.as_ref(),
        Some(&item_doc),
        "typing a unique name selects that item"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == item_doc),
        "picking opens the record"
    );
    // With a record editor active and its first text field focused (selected),
    // Cut is available rather than a map-only stub.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    h.type_text("cut");
    let _ = h.render();
    assert!(
        h.app().search_state.shown.iter().any(|&index| {
            matches!(
                h.app().search_state.entries[index].group,
                crate::shell::search::SearchGroup::Commands
            ) && h.app().search_state.entries[index].text == "Cut"
        }),
        "Cut is available in a record text field"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    let _ = h.render();
    let first_row = h.ui()[pick].selected().expect("a selected recent entry");
    let first_entry = h
        .app()
        .search_state
        .entry_at_row(first_row)
        .expect("recent group's first row is an entry");
    assert_eq!(
        h.app().search_state.entries[first_entry].doc.as_ref(),
        Some(&item_doc),
        "recent items appear first when the query is empty"
    );
    assert!(matches!(
        h.app().search_state.rows.first(),
        Some(crate::shell::search::SearchRow::Heading(title)) if title == "Recent"
    ));
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Reference picker popup also has an accessible name and Esc restores focus.
    let ref_pick = h.app().ref_ui.picker.pick_list();
    assert_eq!(
        h.accessible(ref_pick).map(|accessible| accessible.name),
        Some("Choose a record".to_owned())
    );
    assert!(!project.tables.is_empty());
}

#[test]
fn w4_edits_refresh_search_tabs_grids_tree_and_problems() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("w4-search-refresh") else {
        eprintln!(
            "skipping w4_edits_refresh_search_tabs_grids_tree_and_problems: test data is missing"
        );
        return;
    };
    let Some(npc_key) = npc_with_drops(&project) else {
        eprintln!("skipping w4_edits_refresh: no NPC with drops in test data");
        return;
    };
    let npc_target = RecordRef::new("npcs", npc_key.clone());
    let drops_path = FieldPath::new("drops[0].drops");
    let drop_path = FieldPath::new("drops[0].drops[0].item_id");
    let old_drop = edit::value_at(&project, &npc_target, &drop_path).expect("drop item reference");
    let item_key = match old_drop {
        Value::Ref(RefValue::Key(key)) => key,
        other => panic!("drop item is a key reference: {other:?}"),
    };
    let old_item_name = crate::display::record_name(&project, "items", &item_key);
    let new_item_name = format!("W4 Renamed Item {}", item_key.as_str());
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let npc_grid = {
        let app = h.app();
        let grid = app
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&drops_path))
            .map(|grid| grid.grid)
            .expect("NPC drops grid");
        assert_eq!(h.ui()[grid].cell(0, 0), old_item_name);
        grid
    };

    // Rename the item while the NPC document is open in the background.
    h.send(Msg::Editor(EditorMsg::Str {
        doc: item_doc.clone(),
        path: FieldPath::new("name"),
        value: new_item_name.clone(),
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        h.ui()[npc_grid].cell(0, 0),
        new_item_name,
        "other open docs refresh"
    );
    let item_panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .map(|document| document.panel)
        .expect("item document");
    assert_eq!(
        h.ui()[item_panel].title(),
        new_item_name,
        "open tab title follows the display name"
    );

    // The tree row follows the rename.
    let tree = h.app().project_tree;
    let tree_root = h.ui()[tree].find("table:items");
    if let Some(node) = tree_root
        && h.ui()[tree]
            .find(&format!("record:items:{}", item_key.as_str()))
            .is_none()
    {
        h.send(Msg::Tree(TreeMsg::Expand(node)));
        let _ = h.render();
    }
    let item_node = h.ui()[tree]
        .find(&format!("record:items:{}", item_key.as_str()))
        .expect("item row in the tree");
    assert_eq!(
        h.ui()[tree].caption(item_node),
        Some(new_item_name.as_str())
    );

    // Go to sees the new name and not the old one.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    let _ = h.render();
    h.type_text(&new_item_name);
    let _ = h.render();
    assert!(
        h.app().search_state.shown.iter().any(|&index| {
            let entry = &h.app().search_state.entries[index];
            entry.doc.as_ref() == Some(&item_doc) && entry.text == new_item_name
        }),
        "Go to refresh shows the renamed item"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    let _ = h.render();
    h.type_text(&old_item_name);
    let _ = h.render();
    assert!(
        h.app().search_state.shown.iter().all(|&index| {
            let entry = &h.app().search_state.entries[index];
            !(entry.doc.as_ref() == Some(&item_doc) && entry.text == old_item_name)
        }),
        "Go to no longer lists the stale name"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Problems follow a renamed record that owns a finding.
    let problem_record = {
        let open = h.app().open.as_ref().expect("project open");
        open.problems
            .iter()
            .find_map(|problem| match &problem.location {
                Location::Record { table, key, .. } if table != "maps" => {
                    let has_name = open.project.schema(table).is_some_and(|schema| {
                        schema.fields.iter().any(|field| field.role(&Role::Name))
                    });
                    has_name.then(|| (table.clone(), key.clone()))
                }
                _ => None,
            })
    };
    if let Some((table, key)) = problem_record {
        let doc = DocKey::Record {
            table: table.clone(),
            key: key.clone(),
        };
        m47_v1_open_record(&mut h, &table, &key);
        let old_label = crate::display::record_name(
            &h.app().open.as_ref().expect("project open").project,
            &table,
            &key,
        );
        let new_label = format!("W4 Problem Rename {}", key.as_str());
        h.send(Msg::Editor(EditorMsg::Str {
            doc,
            path: FieldPath::new("name"),
            value: new_label.clone(),
            coalesce: false,
        }));
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(300));
        let _ = h.render();
        assert!(
            h.app()
                .problem_state
                .view
                .iter()
                .any(|row| row.location.starts_with(&new_label)
                    || row.message.contains(&new_label)),
            "Problems shows the renamed record {new_label:?}"
        );
        if old_label != new_label {
            assert!(
                h.app()
                    .problem_state
                    .view
                    .iter()
                    .all(|row| !row.location.starts_with(&old_label)),
                "Problems drops the stale name {old_label:?}"
            );
        }
    }

    // Creating and deleting a record updates search, tree and open tabs.
    let shop_key =
        {
            let open = h.app().open.as_ref().expect("project open");
            let before: BTreeSet<String> = open
                .project
                .tables
                .get("shops")
                .into_iter()
                .flat_map(|shops| shops.keys().map(|key| key.as_str().to_owned()))
                .collect();
            h.send(Msg::Menu(MenuMsg::AddRecord("shops".to_owned())));
            let _ = h.render();
            let open = h.app().open.as_ref().expect("project open");
            let added = open
                .project
                .tables
                .get("shops")
                .into_iter()
                .flat_map(|shops| shops.keys().cloned())
                .find(|key| !before.contains(key.as_str()))
                .expect("Add Shop created a shop");
            let doc = DocKey::Record {
                table: "shops".to_owned(),
                key: added.clone(),
            };
            assert!(
                h.app().documents.iter().any(|document| document.key == doc),
                "the new record opens"
            );
            h.press_key(InputKey::Char('p'), Modifiers::CTRL);
            let _ = h.render();
            let created_name = crate::display::record_name(
                &h.app().open.as_ref().expect("project open").project,
                "shops",
                &added,
            );
            h.type_text(&created_name);
            let _ = h.render();
            assert!(
                h.app().search_state.shown.iter().any(|&index| {
                    h.app().search_state.entries[index].doc.as_ref() == Some(&doc)
                }),
                "search lists the created record"
            );
            h.press_key(InputKey::Escape, Modifiers::NONE);
            let _ = h.render();
            added
        };
    let delete_node = format!("record:shops:{}", shop_key.as_str());
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::Delete,
        node_key: delete_node,
    }));
    let _ = h.render();
    let dialog_form = h
        .app()
        .delete_dialog
        .as_ref()
        .expect("delete confirmation opens")
        .form;
    h.ui().close(dialog_form);
    h.send(Msg::Tree(TreeMsg::DeleteResult(bevel::ModalResult::Ok)));
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(300));
    let deleted_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    assert!(
        !h.app()
            .open
            .as_ref()
            .expect("project open")
            .project
            .tables
            .get("shops")
            .expect("shops table")
            .contains_key(&shop_key),
        "the record is deleted"
    );
    assert!(
        !h.app()
            .documents
            .iter()
            .any(|document| document.key == deleted_doc),
        "the deleted record's tab closes"
    );
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    let deleted_name = crate::display::record_name(&project, "shops", &shop_key);
    h.type_text(&deleted_name);
    let _ = h.render();
    assert!(
        h.app().search_state.shown.iter().all(|&index| {
            h.app().search_state.entries[index].doc.as_ref() != Some(&deleted_doc)
        }),
        "search no longer lists the deleted record"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn w4_problems_empty_states_rule_filter_keyboard_and_places() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("w4-problems") else {
        eprintln!(
            "skipping w4_problems_empty_states_rule_filter_keyboard_and_places: test data is missing"
        );
        return;
    };
    let problems_panel = h.app().problems_panel;
    h.ui().activate_panel(problems_panel);
    let _ = h.render();
    let list = h.app().problems_list;
    let original_rows = h.ui()[list].len();
    assert!(original_rows > 0, "the test project has problems");
    let empty = h.app().problem_state.empty_label;
    assert!(!h.ui()[empty].is_visible());
    assert!(!h.app().problem_state.rule_categories.is_empty());

    // Keyboard: arrows move selection, Enter opens the selected problem.
    h.ui().focus(list);
    let _ = h.render();
    h.press_key(InputKey::Down, Modifiers::NONE);
    let _ = h.render();
    let first = h.ui()[list]
        .selection()
        .expect("Down selects a problem row");
    h.press_key(InputKey::Down, Modifiers::NONE);
    let _ = h.render();
    let second = h.ui()[list].selection().expect("second row selected");
    assert_ne!(first, second, "arrows move the Problems selection");
    assert!(
        h.app().documents.is_empty(),
        "selection alone does not open a document"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        !h.app().documents.is_empty(),
        "Enter opens the selected problem's location"
    );

    // Rule/category filter.
    h.send(Msg::Problems(ProblemsMsg::ClearFilters));
    let _ = h.render();
    let combo = h.app().problem_state.rule_combo;
    let first_rule = h.app().problem_state.rule_categories[0].clone();
    h.send(Msg::Problems(ProblemsMsg::SetRuleFilter(Some(1))));
    let _ = h.render();
    assert_eq!(h.ui()[combo].selection(), Some(1));
    assert_eq!(h.ui()[combo].text(), first_rule);
    assert!(!h.app().problem_state.view.is_empty());
    assert!(
        h.app()
            .problem_state
            .view
            .iter()
            .all(|row| row.category == first_rule),
        "rule filter keeps only {first_rule:?}"
    );
    h.send(Msg::Problems(ProblemsMsg::ClearFilters));
    let _ = h.render();
    assert_eq!(h.ui()[combo].selection(), Some(0));
    assert_eq!(h.ui()[list].len(), original_rows);

    // All severities hidden: explicit empty state and clear action.
    for severity in [Severity::Error, Severity::Warning, Severity::Info] {
        h.send(Msg::Problems(ProblemsMsg::SetSeverity(severity, false)));
    }
    let _ = h.render();
    assert_eq!(h.ui()[list].len(), 0);
    let empty = h.app().problem_state.empty_label;
    let clear = h.app().problem_state.clear_link;
    assert!(h.ui()[empty].is_visible());
    assert_eq!(h.ui()[empty].caption(), "All severities hidden");
    assert!(h.ui()[clear].is_visible());
    h.send(Msg::Problems(ProblemsMsg::ClearFilters));
    let _ = h.render();
    assert!(!h.ui()[empty].is_visible());
    assert!(!h.ui()[clear].is_visible());
    assert_eq!(h.ui()[list].len(), original_rows);

    // Grouped rows expose their places without the mouse.
    let grouped = h
        .app()
        .problem_state
        .view
        .iter()
        .position(|row| row.count > 1)
        .expect("a grouped problem row");
    h.ui()[list].select(Some(grouped));
    h.send(Msg::Problems(ProblemsMsg::SelectionChanged));
    // A map workspace auto-hides the bottom docks; reopen Problems as a user
    // would through the auto-hide flyout before focusing its grouped-row button.
    let problems_panel = h.app().problems_panel;
    h.ui().set_panel_auto_hidden(problems_panel, false);
    h.ui().activate_panel(problems_panel);
    let _ = h.render();
    let dock_host = h.app().dock;
    let active_probs = h.ui()[dock_host].is_panel_active(crate::shell::dock::PROBLEMS_ID);
    assert_eq!(active_probs, Some(true), "Problems is active again");
    let places = h.app().problem_state.places_button;
    // Enter above opened a map, which collapses the bottom dock; bring
    // Problems back the way a user would before using its buttons.
    h.ui().activate_panel(problems_panel);
    let _ = h.render();
    h.ui().focus(places);
    let _ = h.render();
    assert!(
        h.ui()[places].is_enabled(),
        "Go to Place enables for a grouped row"
    );
    assert!(h.has_focus(places));
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.ui().has_popup(),
        "Go to Place opens the keyboard place menu"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // The row context menu numbers the same places from 1, matching the button menu.
    h.send(Msg::Problems(ProblemsMsg::ContextMenu {
        row: grouped,
        point: Point::new(8, 8),
    }));
    let _ = h.render();
    let context_items: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption)
        .collect();
    let place_submenu = context_items
        .iter()
        .position(|caption| caption.contains("Place"))
        .unwrap_or_else(|| panic!("context menu has a place submenu: {context_items:?}"));
    for _ in 0..=place_submenu {
        h.press_key(InputKey::Down, Modifiers::NONE);
        let _ = h.render();
    }
    h.press_key(InputKey::Right, Modifiers::NONE);
    let _ = h.render();
    let place_items: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption)
        .collect();
    assert!(
        place_items.iter().any(|caption| caption.starts_with("1. ")),
        "context menu places start at 1: {place_items:?}"
    );
    assert!(
        place_items
            .iter()
            .all(|caption| !caption.starts_with("0. ")),
        "context menu places have no 0 index: {place_items:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // A project with no findings shows "No problems found".
    let empty_temp = TempDir::new("w4-problems-empty");
    let config = empty_temp.path.join("config");
    let project_dir = empty_temp.path.join("blank_project");
    fs::create_dir_all(&config).expect("create config dir");
    let mut blank = Project::from_preset("0.3.x", "Blank W4").expect("blank project preset");
    blank
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save blank project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("GPU adapter");
    w4_wait_project(&mut h);
    if h.app().problem_state.all().is_empty() {
        let panel = h.app().problems_panel;
        h.ui().activate_panel(panel);
        let _ = h.render();
        let empty = h.app().problem_state.empty_label;
        assert!(h.ui()[empty].is_visible());
        assert_eq!(h.ui()[empty].caption(), "No problems found");
    }
}

#[test]
fn w4_search_and_problems_screenshots_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w4_search_and_problems_screenshots_both_sizes: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping w4_search_and_problems_screenshots_both_sizes: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("w4-search-shots");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).expect("create project dir");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let config = temp.path.join(format!("config-{width}"));
        fs::create_dir_all(&config).expect("create config dir");
        let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        w4_wait_project(&mut h);
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();

        h.press_key(InputKey::Char('p'), Modifiers::CTRL);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w4-search-palette-empty-{width}.png"));
        h.type_text("wraith");
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w4-search-palette-mixed-{width}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        let problems_panel = h.app().problems_panel;
        h.ui().activate_panel(problems_panel);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w4-search-problems-filled-{width}.png"));
        for severity in [Severity::Error, Severity::Warning, Severity::Info] {
            h.send(Msg::Problems(ProblemsMsg::SetSeverity(severity, false)));
        }
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("w4-search-problems-empty-{width}.png"));
    }
}

#[test]
fn w4_palette_hides_unavailable_commands_without_a_project() {
    let temp = TempDir::new("w4-palette-no-project");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("create config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let _ = h.render();
    let _ = h.render();
    let previous_focus = h.ui().focused();
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    assert!(
        h.app().search_state.open,
        "the palette opens without a project"
    );
    let commands: Vec<String> = h
        .app()
        .search_state
        .entries
        .iter()
        .filter(|entry| matches!(entry.group, crate::shell::search::SearchGroup::Commands))
        .map(|entry| entry.text.clone())
        .collect();
    for available in [
        "New Project\u{2026}",
        "Open Project\u{2026}",
        "Import\u{2026}",
        "Options\u{2026}",
        "EO Studio Help",
    ] {
        assert!(
            commands.iter().any(|command| command == available),
            "no-project palette offers {available:?}: {commands:?}"
        );
    }
    for unavailable in [
        "Save",
        "Save All",
        "Close Project",
        "Undo",
        "Redo",
        "Cut",
        "Copy",
        "Paste",
        "Delete",
        "Find\u{2026}",
        "Go To\u{2026}",
        "Validate",
        "Export Vanilla Server\u{2026}",
        "Update Schemas from Preset\u{2026}",
    ] {
        assert!(
            !commands.iter().any(|command| command == unavailable),
            "unavailable command {unavailable:?} is hidden: {commands:?}"
        );
    }
    h.type_text("save");
    let _ = h.render();
    assert!(
        h.app().search_state.shown.is_empty(),
        "searching for an unavailable command returns no row to run"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.app().open.is_none(),
        "Enter never runs a hidden command stub"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(h.ui().focused(), previous_focus, "Esc restores focus");

    // Clicking away closes the popup and also restores the prior control.
    h.press_key(InputKey::Char('p'), Modifiers::CTRL);
    let _ = h.render();
    assert!(h.app().search_state.open);
    h.click(Point::new(900, 700));
    let _ = h.render();
    assert!(
        !h.app().search_state.open,
        "clicking away closes the palette"
    );
    assert_eq!(
        h.ui().focused(),
        previous_focus,
        "clicking away restores focus to the prior control"
    );
}

#[test]
fn w6_navigation_history_records_quests_maps_keys_mouse_and_toolbar() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("w6-navigation-history", 1100, 720)
    else {
        eprintln!("skipping w6_navigation_history_records_quests_maps: test data missing");
        return;
    };
    let item_key = item_for_ref_test(&project);
    let class_key = match project
        .tables
        .get("items")
        .and_then(|items| items.get(&item_key))
        .and_then(|record| record.get("class_requirement"))
    {
        Some(Value::Ref(RefValue::Key(key))) => key.clone(),
        other => panic!("item class reference: {other:?}"),
    };
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    let name_edit = {
        h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
        let _ = h.render();
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == item_doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("item editor");
        match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("item name binding: {other:?}"),
        }
    };
    h.focus_widget(name_edit);
    assert!(
        h.has_focus(name_edit),
        "item name edit has focus before following"
    );
    assert!(
        !h.app().nav_history.can_back(),
        "opening the first document starts a fresh history"
    );

    // Following a reference link pushes the item location.
    h.send(Msg::Editor(EditorMsg::OpenRef {
        doc: item_doc.clone(),
        path: FieldPath::new("class_requirement"),
    }));
    let _ = h.render();
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(class_doc.panel_id().as_str()),
        "following the reference opens the class document"
    );
    assert!(h.app().nav_history.can_back());
    assert!(!h.app().nav_history.can_forward());
    let toolbar = h.app().toolbar;
    assert!(h.ui()[toolbar].is_button_visible(crate::shell::toolbar::BACK));
    assert!(h.ui()[toolbar].is_button_visible(crate::shell::toolbar::FORWARD));
    assert!(h.ui()[toolbar].is_button_enabled(crate::shell::toolbar::BACK));
    assert!(!h.ui()[toolbar].is_button_enabled(crate::shell::toolbar::FORWARD));

    // Alt+Left returns to the item and restores the focused field; Alt+Right returns.
    h.press_key(InputKey::Left, Modifiers::ALT);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_doc.panel_id().as_str()),
        "Alt+Left goes back to the item document"
    );
    assert!(
        h.has_focus(name_edit),
        "Back restores the record field that was focused"
    );
    h.press_key(InputKey::Right, Modifiers::ALT);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(class_doc.panel_id().as_str()),
        "Alt+Right goes forward to the class document"
    );

    // The main toolbar arrows use the same shared history.
    click_toolbar_button(&mut h, crate::shell::toolbar::BACK);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_doc.panel_id().as_str())
    );
    click_toolbar_button(&mut h, crate::shell::toolbar::FORWARD);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(class_doc.panel_id().as_str())
    );

    // Mouse Back/Forward side buttons navigate from a record editor too.
    let class_panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == class_doc)
        .map(|document| document.panel)
        .expect("class panel");
    let class_rect = h.widget_rect(class_panel).expect("class panel visible");
    h.pointer_move(Point::new(
        class_rect.x + class_rect.width / 2,
        class_rect.y + class_rect.height / 2,
    ));
    h.mouse_button(MouseButton::Back, true);
    h.mouse_button(MouseButton::Back, false);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_doc.panel_id().as_str()),
        "mouse Back returns to the item"
    );
    h.mouse_button(MouseButton::Forward, true);
    h.mouse_button(MouseButton::Forward, false);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(class_doc.panel_id().as_str()),
        "mouse Forward returns to the class"
    );

    // Quests and maps share the same history stack.
    let quest_key = project
        .quests
        .keys()
        .next()
        .cloned()
        .expect("a quest in the test project");
    let quest_doc = DocKey::Quest(quest_key);
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(quest_doc.panel_id().as_str())
    );
    let map_key = project
        .map_documents
        .keys()
        .next()
        .cloned()
        .expect("a map in the test project");
    let map_doc = DocKey::Map(map_key);
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(map_doc.panel_id().as_str())
    );
    h.press_key(InputKey::Left, Modifiers::ALT);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(quest_doc.panel_id().as_str()),
        "Back from a map returns to the quest location"
    );
    h.press_key(InputKey::Right, Modifiers::ALT);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(map_doc.panel_id().as_str()),
        "Forward returns to the map location"
    );
}

#[test]
fn ux_shell_maximised_window_fills_desktop_and_keeps_status_bar_inside() {
    for (width, height) in [(1024u32, 768u32), (1920u32, 1080u32)] {
        let temp = TempDir::new(&format!("ux-shell-maximize-{width}x{height}"));
        let config = temp.path.join("config");
        fs::create_dir_all(&config).expect("create test config directory");
        let _hooks = TestHooks::set(Some(config), None);
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        maximize_main_form(&mut h);
        assert_main_window_fills(&h, width, height);
        let image = h.render();
        assert_eq!(
            (image.width, image.height),
            (width, height),
            "the capture is exactly the {width}x{height} desktop"
        );
    }
}

#[test]
fn r2_find_search_best_matches_words_exact_name_and_loose_commands_last() {
    let temp = TempDir::new("r2-search-rank");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let mut project = Project::from_preset("0.3.x", "Search Test").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let name_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::Name))
        .expect("name role")
        .name
        .clone();
    for (key_text, name) in [
        ("wolf", "Wolf"),
        ("cave_wolf", "Cave of the Wolf"),
        ("wolf_fang", "Wolf Fang"),
        ("cave_bear", "Cave Bear"),
        ("openf", "Openf"),
        ("open", "Open"),
    ] {
        let mut record = eostudio_core::project::blank_record(&schema);
        record.insert(name_field.clone(), Value::Str(name.to_owned()));
        project.insert_record("items", Key::new(key_text).expect("key"), record);
    }
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();

    let query = |h: &mut Harness<App>, text: &str| -> Vec<String> {
        h.press_key(InputKey::Char('p'), Modifiers::CTRL);
        let _ = h.render();
        h.type_text(text);
        let _ = h.render();
        let state = &h.app().search_state;
        let titles: Vec<String> = state
            .shown
            .iter()
            .map(|&index| state.entries[index].text.clone())
            .collect();
        assert!(
            matches!(
                state.rows.first(),
                Some(crate::shell::search::SearchRow::Heading(title)) if title == "Best Matches"
            ),
            "query {text:?} starts with Best Matches: {:?}",
            state.rows
        );
        titles
    };

    // Each word matches on its own in any order, and all words must match.
    let titles = query(&mut h, "wolf cave");
    assert!(
        titles.iter().any(|title| title == "Cave of the Wolf"),
        "words match in any order: {titles:?}"
    );
    assert!(
        !titles.iter().any(|title| title == "Cave Bear"),
        "every word must match: {titles:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // An exact name always comes first, even in palette mode where commands are first.
    let titles = query(&mut h, "open");
    assert_eq!(
        titles.first().map(String::as_str),
        Some("Open"),
        "exact name comes first: {titles:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // Loose command matches come after direct matches.
    let titles = query(&mut h, "openf");
    let direct = titles
        .iter()
        .position(|title| title == "Openf")
        .expect("direct record match");
    let loose = titles
        .iter()
        .position(|title| title == "Open Formulas")
        .expect("loose command match");
    assert!(
        direct < loose,
        "loose command comes last after direct matches: {titles:?}"
    );
    assert_eq!(
        titles.last().map(String::as_str),
        Some("Open Formulas"),
        "the loose command is the last row: {titles:?}"
    );
}

#[test]
fn r2_find_start_reopens_last_project_with_map_position() {
    let temp = TempDir::new("r2-start-reopen");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Start Test").expect("preset");
    let schema = project.map_schema().expect("maps schema").clone();
    let mut map = eostudio_core::map_model::MapDocument::empty(&schema);
    eostudio_core::map_model::set_map_name(&mut map, &schema, "Home");
    eostudio_core::map_model::set_map_size(&mut map, &schema, 20, 20);
    project.insert_map_document(Key::new("home").expect("key"), map);
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save");
    let settings = Settings {
        recent_projects: vec![project_dir.to_string_lossy().into_owned()],
        ..Settings::default()
    };
    assert!(settings.reopen_last_project, "reopen is on by default");
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("settings toml"),
    )
    .expect("seed settings");
    let map_key = Key::new("home").expect("key");
    {
        let _hooks = TestHooks::set(Some(config.clone()), None);
        let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "startup load timed out");
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        let _ = h.render();
        let doc = m47_v1_open_map(&mut h, &map_key);
        let _ = h.render();
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: doc.clone(),
            zoom: 200,
        }));
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: doc.clone(),
            tile: Some((7, 9)),
        }));
        let _ = h.render();
        let index = doc_index(&h, &doc);
        let map_state = h.app().documents[index].map.as_ref().expect("map document");
        assert_eq!(map_state.zoom, 200);
        assert_eq!(map_state.center, (7, 9));
        h.send(Msg::Menu(MenuMsg::CloseProject));
        let _ = h.render();
        assert!(h.app().open.is_none(), "project closed");
        let saved = Settings::load();
        let workspace = saved.workspace_for(&Settings::project_key(&project_dir));
        assert!(
            workspace
                .map_positions
                .values()
                .any(|position| position.center == (7, 9) && position.zoom == 200),
            "workspace saved the map position and zoom"
        );
    }

    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "auto-open load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    let reopened = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Map(map_key.clone()))
        .expect("map tab restored");
    let map_state = reopened.map.as_ref().expect("map state");
    assert_eq!(map_state.center, (7, 9), "map center restored");
    assert_eq!(map_state.zoom, 200, "map zoom restored");
}

#[test]
fn r2_find_failed_auto_open_falls_back_to_welcome_without_retry() {
    let temp = TempDir::new("r2-start-fail");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let missing = temp.path.join("missing_project");
    let settings = Settings {
        recent_projects: vec![missing.to_string_lossy().into_owned()],
        ..Settings::default()
    };
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("settings toml"),
    )
    .expect("seed settings");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(30);
    while h.app().welcome_panel.is_none() {
        assert!(
            Instant::now() < deadline,
            "failed auto-open did not fall back to the welcome page"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    assert!(h.app().open.is_none());
    let attempts = h
        .app()
        .output_lines
        .iter()
        .filter(|line| line.starts_with("Opening project:"))
        .count();
    assert_eq!(attempts, 1, "the failed project is not opened again");
    h.run_timers();
    let _ = h.render();
    assert_eq!(
        h.app()
            .output_lines
            .iter()
            .filter(|line| line.starts_with("Opening project:"))
            .count(),
        1,
        "no retry loop after the failed auto-open"
    );
}

#[test]
fn r2_find_shortcuts_toolbar_view_and_problem_navigation() {
    let Some((mut h, _temp, _hooks, _project)) = g1_import_project("r2-shortcuts") else {
        eprintln!("skipping r2_find_shortcuts_toolbar_view: test data is missing");
        return;
    };
    use crate::shell::commands::{CommandId, spec_for};
    assert_eq!(
        spec_for(CommandId::BuildProject).shortcut,
        Some(bevel::Shortcut::key(InputKey::F(7)))
    );
    assert_eq!(
        spec_for(CommandId::NextProblem).shortcut,
        Some(bevel::Shortcut::key(InputKey::F(8)))
    );
    assert_eq!(
        spec_for(CommandId::PreviousProblem).shortcut,
        Some(bevel::Shortcut::new(InputKey::F(8), Modifiers::SHIFT))
    );
    assert_eq!(
        spec_for(CommandId::GitCommit).shortcut,
        None,
        "Ctrl+Enter is handled by focus, not by the menu shortcut"
    );
    assert_eq!(
        spec_for(CommandId::ReopenClosedTab).shortcut,
        Some(bevel::Shortcut::new(
            InputKey::Char('t'),
            Modifiers {
                ctrl: true,
                shift: true,
                ..Modifiers::NONE
            }
        ))
    );
    let toolbar = h.app().toolbar;
    for (index, needle) in [
        (crate::shell::toolbar::SEARCH, "Find"),
        (crate::shell::toolbar::BUILD, "Build"),
    ] {
        assert!(
            h.ui()[toolbar].is_button_visible(index),
            "toolbar button {index} is visible"
        );
        let hint = h.ui()[toolbar].button_hint(index).unwrap_or("");
        assert!(
            hint.contains(needle),
            "toolbar hint names {needle}: {hint:?}"
        );
    }
    let menu = crate::shell::menus::main_menu(&[], &[]);
    let view_items: Vec<String> = menu
        .items()
        .iter()
        .find(|item| item.caption() == "&View")
        .and_then(bevel::MenuItem::submenu)
        .map(|view| {
            view.items()
                .iter()
                .map(|item| item.caption().replace('&', ""))
                .collect()
        })
        .unwrap_or_default();
    for expected in ["Find", "Git"] {
        assert!(
            view_items.iter().any(|caption| caption == expected),
            "View menu lists {expected}: {view_items:?}"
        );
    }
    let view_menu = menu
        .items()
        .iter()
        .find(|item| item.caption() == "&View")
        .and_then(bevel::MenuItem::submenu)
        .expect("View submenu");
    for panel in ["&Project", "Pro&blems", "&Output", "&Find", "&Git"] {
        let item = view_menu
            .items()
            .iter()
            .find(|item| item.caption() == panel)
            .unwrap_or_else(|| panic!("View menu has {panel}"));
        assert_eq!(
            item.image_index(),
            None,
            "View panel toggle {panel} uses the check mark, not an icon"
        );
        assert!(
            item.is_checked(),
            "panel starts open in a fresh menu: {panel}"
        );
    }
    click_toolbar_button(&mut h, crate::shell::toolbar::SEARCH);
    let _ = h.render();
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].is_panel_active(crate::shell::dock::FIND_ID),
        Some(true),
        "Search opens Find Results"
    );
    assert_eq!(
        h.ui()[dock].is_panel_closed(crate::shell::dock::FIND_ID),
        Some(false),
        "Search shows the Find panel instead of closing it"
    );

    h.press_key(InputKey::F(7), Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().build_dialog.is_some(), "F7 opens Build");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    let output_panel = h.app().output_panel;
    let problems_panel = h.app().problems_panel;
    h.ui().activate_panel(output_panel);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].is_panel_active(crate::shell::dock::PROBLEMS_ID),
        Some(false)
    );
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].is_panel_active(crate::shell::dock::PROBLEMS_ID),
        Some(true),
        "View > Problems brings the hidden panel to the front"
    );
    assert_eq!(
        h.ui()[dock].is_panel_closed(crate::shell::dock::PROBLEMS_ID),
        Some(false),
        "the first View toggle does not close it"
    );
    h.send(Msg::View(ViewMsg::TogglePanel(PanelKind::Problems)));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].is_panel_closed(crate::shell::dock::PROBLEMS_ID),
        Some(true),
        "View > Problems closes it when already in front"
    );
    h.ui().show_panel(problems_panel);

    assert!(
        h.app().problem_state.view.len() > 1,
        "fixture has several problem rows"
    );
    let list = h.app().problems_list;
    let tree = h.app().project_tree;
    h.ui().focus(tree);
    h.press_key(InputKey::F(8), Modifiers::NONE);
    let _ = h.render();
    let first = h.ui()[list].selection().expect("F8 selects a problem");
    h.press_key(InputKey::F(8), Modifiers::NONE);
    let _ = h.render();
    let second = h.ui()[list].selection().expect("F8 advances");
    assert_ne!(first, second, "F8 moves to the next problem");
    h.press_key(InputKey::F(8), Modifiers::SHIFT);
    let _ = h.render();
    assert_eq!(
        h.ui()[list].selection(),
        Some(first),
        "Shift+F8 goes back to the previous problem"
    );
}

#[test]
fn r2_find_validation_reruns_after_stale_edit() {
    let Some((mut h, _temp, _hooks, project)) = g1_import_project("r2-valid-rerun") else {
        eprintln!("skipping r2_find_validation_reruns: test data is missing");
        return;
    };
    use crate::msg::ProblemsMsg;
    let key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    let doc = m47_v1_open_record(&mut h, "items", &key);
    let stale_token = h.app().problem_state.generation;
    let status = h.app().status;
    crate::shell::status::set_message(h.ui(), status, "Validating project\u{2026}");
    // An edit while a background validation is running moves the generation on.
    h.send(Msg::Editor(EditorMsg::Str {
        doc,
        path: FieldPath::new("name"),
        value: "Validation Edit".to_owned(),
        coalesce: false,
    }));
    assert_ne!(
        h.app().problem_state.generation,
        stale_token,
        "the edit bumped the validation generation"
    );
    let expected_problems = h.app().problem_state.all().len();
    h.send(Msg::Problems(ProblemsMsg::FullReady {
        linkable_numbers: 0,
        token: stale_token,
        problems: vec![],
        validate_ms: 60,
        announce: true,
    }));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let _ = h.render();
        let message = h.ui()[status].text(0).unwrap_or("").to_owned();
        if message.starts_with("Validated project:") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "a stale validation result never re-ran: {message:?}"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.starts_with("Validated project:"),
        "a stale validation result runs again and replaces the status: {message:?}"
    );
    assert_eq!(
        h.app().problem_state.all().len(),
        expected_problems,
        "the rerun validates the current project instead of dropping the result"
    );
    assert!(
        h.app().problem_state.timer.is_none(),
        "no stale debounce timer is left pending"
    );
}

#[test]
#[ignore = "r2-find review screenshots at 1024x768 and 1920x1080"]
fn r2_find_review_screenshots_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2_find_review_screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r2_find_review_screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("r2-find-shots");
    let project_dir = temp.path.join("project");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_keys = m47_v1_sorted_keys(&project, "items");
    assert!(item_keys.len() >= 2, "fixture has item rows");

    for (width, height) in [(1024, 768), (1920, 1080)] {
        let config = temp.path.join(format!("config-{width}"));
        fs::create_dir_all(&config).expect("config dir");
        let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        w4_wait_project(&mut h);
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        let _ = h.render();
        let _ = h.render();

        let doc1 = m47_v1_open_record(&mut h, "items", &item_keys[0]);
        let doc2 = m47_v1_open_record(&mut h, "items", &item_keys[1]);
        let _ = h.render();

        // Expanded tree with duplicate detail and Ctrl multi-selection.
        let tree = h.app().project_tree;
        let items_node = h.ui()[tree].find("table:items").expect("Items node");
        h.send(Msg::Tree(TreeMsg::Expand(items_node)));
        let _ = h.render();
        let tree = h.app().project_tree;
        let rows = h.ui()[tree]
            .children(items_node)
            .expect("expanded Items rows")
            .to_vec();
        assert!(rows.len() >= 2, "fixture has visible item rows");
        let row1 = fb5_tree_label_point(&mut h, rows[0]).expect("first visible row point");
        let row2 = fb5_tree_label_point(&mut h, rows[1]).expect("second visible row point");
        h.click(row1);
        h.hold(Modifiers::CTRL);
        h.click(row2);
        h.hold(Modifiers::NONE);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-find-tree-multi-{width}.png"));

        // F2 edits the tree label in place; Esc leaves it unchanged.
        let tree = h.app().project_tree;
        h.focus_widget(tree);
        h.press_key(InputKey::F(2), Modifiers::NONE);
        let _ = h.render();
        let tree = h.app().project_tree;
        assert!(
            h.ui()[tree].editing().is_some(),
            "F2 opens the inline label editor"
        );
        save_app_screenshot(&mut h, &format!("r2-find-inline-rename-{width}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Duplicate names in the Project tree and Search show plain schema words.
        h.send(Msg::Tree(TreeMsg::FilterChanged("leather".to_owned())));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-fix-tree-duplicate-{width}.png"));
        h.send(Msg::Tree(TreeMsg::FilterChanged(String::new())));
        let _ = h.render();
        h.press_key(InputKey::Char('p'), Modifiers::CTRL);
        let _ = h.render();
        h.type_text("leather");
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-fix-search-duplicate-{width}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        // Tab context menu with Show in Project Tree, Close Others and Reopen.
        let dock = h.app().dock;
        let panel_id = doc2.panel_id();
        let host_rect = h.widget_rect(dock).expect("dock host");
        let tab = h.ui()[dock].tab_rect(&panel_id).expect("active tab");
        let point = Point::new(
            host_rect.x + tab.x + tab.width / 2,
            host_rect.y + tab.y + tab.height / 2,
        );
        h.right_click(point);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-find-tab-menu-{width}.png"));
        m47_v1_close_menus(&mut h);
        let _ = h.render();

        // View menu with Find and Git entries.
        h.press_key(InputKey::Char('v'), Modifiers::ALT);
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-fix-view-menu-{width}.png"));
        save_app_screenshot(&mut h, &format!("r2-find-view-menu-{width}.png"));
        m47_v1_close_menus(&mut h);
        let _ = h.render();

        // Options dialog with "Reopen last project on start".
        h.send(Msg::Menu(MenuMsg::Options));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-find-options-{width}.png"));
        let cancel = h
            .widgets::<bevel::Button<Msg>>()
            .into_iter()
            .find(|button| {
                h.widget_rect(*button).is_some()
                    && h.ui()[*button].caption().replace('&', "") == "Cancel"
            })
            .expect("Options Cancel button");
        h.click_widget(cancel);
        let _ = h.render();

        // Close All prompt listing both unsaved records.
        for (index, doc) in [&doc1, &doc2].into_iter().enumerate() {
            h.send(Msg::Editor(EditorMsg::Str {
                doc: doc.clone(),
                path: FieldPath::new("name"),
                value: format!("Unsaved {index}"),
                coalesce: false,
            }));
        }
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::CloseAllDocuments));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-find-close-all-{width}.png"));
        h.send(Msg::Document(DocumentMsg::CloseBulkPromptResult(
            bevel::ModalResult::Cancel,
        )));
        let _ = h.render();

        // Validation Errors build dialog with display helpers and Show Problems.
        h.send(Msg::Menu(MenuMsg::BuildProject));
        let _ = h.render();
        let deep_row = h
            .app()
            .build_dialog
            .as_ref()
            .and_then(|dialog| dialog.names.iter().position(|name| name == "deep"))
            .expect("deep target");
        h.send(Msg::Work(crate::dialogs::messages::WorkMsg::BuildSelect(
            deep_row,
        )));
        let _ = h.render();
        let ok = h.app().build_dialog.as_ref().expect("build dialog").ok;
        h.click_widget(ok);
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let _ = h.render();
            let found = h.widgets::<bevel::Button<Msg>>().into_iter().any(|button| {
                h.widget_rect(button).is_some()
                    && h.ui()[button].caption().replace('&', "") == "Build Anyway"
            });
            if found {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "Validation Errors dialog did not open"
            );
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        save_app_screenshot(&mut h, &format!("r2-find-build-validation-{width}.png"));
    }
}

#[test]
fn r2_fix_interrupted_auto_open_shows_welcome_and_clears_after_open() {
    let temp = TempDir::new("r2-fix-crash-marker");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Marker Project").expect("preset");
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let settings = Settings {
        recent_projects: vec![project_dir.to_string_lossy().into_owned()],
        reopen_last_project: true,
        auto_open_in_progress: true,
        ..Settings::default()
    };
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("settings toml"),
    )
    .expect("seed settings");
    let _hooks = TestHooks::set(Some(config.clone()), None);
    let mut h = Harness::<App>::new(1100, 720).expect("GPU adapter");
    let _ = h.render();
    assert!(
        h.app().open.is_none(),
        "a leftover in-progress marker prevents auto-opening again"
    );
    assert!(h.app().welcome_panel.is_some(), "Welcome page is shown");
    let visible_labels: Vec<Handle<Label>> = h
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h.widget_rect(*label).is_some())
        .collect();
    let labels: String = visible_labels
        .iter()
        .map(|label| h.ui()[*label].caption().to_owned())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        labels.contains("did not finish opening"),
        "Welcome explains why the project was not reopened: {labels:?}"
    );
    assert!(
        Settings::load().auto_open_in_progress,
        "marker stays set until a project actually loads"
    );

    h.send(Msg::Menu(MenuMsg::OpenRecent(project_dir.clone())));
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "manual open timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    assert!(h.app().welcome_panel.is_none());
    assert!(
        !Settings::load().auto_open_in_progress,
        "loading the project clears the marker"
    );
}

#[test]
fn r2_fix_cli_project_wins_over_reopen_and_clears_marker() {
    let temp = TempDir::new("r2-fix-cli-precedence");
    let config = temp.path.join("config");
    let recent_dir = temp.path.join("recent");
    let cli_dir = temp.path.join("cli");
    fs::create_dir_all(&config).expect("config dir");
    for (dir, name) in [(&recent_dir, "Recent Project"), (&cli_dir, "CLI Project")] {
        let mut project = Project::from_preset("0.3.x", name).expect("preset");
        project
            .save(&NativeFs, &dir.to_string_lossy())
            .expect("save project");
    }
    let settings = Settings {
        recent_projects: vec![recent_dir.to_string_lossy().into_owned()],
        reopen_last_project: true,
        auto_open_in_progress: true,
        ..Settings::default()
    };
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("settings toml"),
    )
    .expect("seed settings");
    let _hooks = TestHooks::set(Some(config), Some(cli_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "CLI project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
    let open = h.app().open.as_ref().expect("project open");
    assert_eq!(open.path, cli_dir, "command-line project opens");
    assert!(
        h.app()
            .output_lines
            .iter()
            .all(|line| !line.contains(&recent_dir.to_string_lossy().into_owned())),
        "the recent project is not auto-opened when a CLI project is given"
    );
    assert!(
        !Settings::load().auto_open_in_progress,
        "loading the CLI project clears the marker"
    );
}

#[test]
fn r2_fix2_exit_while_auto_open_loading_clears_marker() {
    let temp = TempDir::new("r2-fix2-exit-loading");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("config dir");
    let mut project = Project::from_preset("0.3.x", "Slow Load Project").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    for index in 0..400u32 {
        let mut record = eostudio_core::project::blank_record(&schema);
        record.insert("name".to_owned(), Value::Str(format!("Item {index}")));
        project.insert_record(
            "items",
            Key::new(format!("item_{index:04}")).expect("key"),
            record,
        );
    }
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save project");
    let settings = Settings {
        recent_projects: vec![project_dir.to_string_lossy().into_owned()],
        reopen_last_project: true,
        auto_open_in_progress: false,
        ..Settings::default()
    };
    fs::write(
        config.join("settings.toml"),
        toml::to_string(&settings).expect("settings toml"),
    )
    .expect("seed settings");
    let _hooks = TestHooks::set(Some(config.clone()), None);
    let mut h = Harness::<App>::new(1100, 720).expect("GPU adapter");
    assert!(
        h.app().open.is_none() && h.app().pending_load.is_some(),
        "the automatic open is still in progress"
    );
    assert!(
        Settings::load().auto_open_in_progress,
        "the in-progress marker was saved before loading"
    );
    h.send(Msg::Menu(MenuMsg::Exit));
    let _ = h.render();
    assert!(
        !Settings::load().auto_open_in_progress,
        "a normal exit while loading clears the in-progress marker"
    );
    drop(h);

    let mut next = Settings::load();
    next.reopen_last_project = false;
    next.save().expect("save next settings");
    let _hooks2 = TestHooks::set(Some(config), None);
    let mut h2 = Harness::<App>::new(1100, 720).expect("GPU adapter");
    let _ = h2.render();
    assert!(h2.app().welcome_panel.is_some());
    let visible_labels: Vec<Handle<Label>> = h2
        .widgets::<Label>()
        .into_iter()
        .filter(|label| h2.widget_rect(*label).is_some())
        .collect();
    let labels: String = visible_labels
        .iter()
        .map(|label| h2.ui()[*label].caption().to_owned())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !labels.contains("did not finish opening"),
        "next start does not claim the project failed to open: {labels:?}"
    );
}

fn wait_for_open(h: &mut Harness<App>, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let _ = h.render();
}

fn save_badge_project(
    label: &str,
    with_error: bool,
    with_warning: bool,
    git_clean_file: bool,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    save_badge_project_sized(label, with_error, with_warning, git_clean_file, 1100, 720)
}

fn save_badge_project_sized(
    label: &str,
    with_error: bool,
    with_warning: bool,
    git_clean_file: bool,
    width: u32,
    height: u32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    let mut project = Project::from_preset("0.3.x", "Badge Test Project").expect("preset");
    let schema = project.schema("items").expect("items schema").clone();
    let mut sword = eostudio_core::project::blank_record(&schema);
    sword.insert("name".into(), Value::Str("Wraith Sword".into()));
    sword.insert("type".into(), Value::Enum("Weapon".into()));
    project.insert_record("items", Key::new("wraith_sword").unwrap(), sword);
    if with_error {
        let mut broken = eostudio_core::project::blank_record(&schema);
        broken.insert(
            "name".into(),
            Value::Str(format!("Broken {}", "x".repeat(300))),
        );
        broken.insert("type".into(), Value::Enum("Weapon".into()));
        project.insert_record("items", Key::new("broken_blade").unwrap(), broken);
    }
    if with_warning {
        project.insert_client_file("help/bad.txt".to_owned(), b"<bogus>\n".to_vec());
    }
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save project");
    if git_clean_file {
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(&project_dir)
                .args(args)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_NAME", "System Author")
                .env("GIT_AUTHOR_EMAIL", "system-author@example.test")
                .env("GIT_COMMITTER_NAME", "System Committer")
                .env("GIT_COMMITTER_EMAIL", "system-committer@example.test")
                .output()
                .expect("run git");
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        };
        run(&["init", "-b", "main"]);
        run(&["add", "-A"]);
        run(&["commit", "-m", "initial"]);
        let item_path = project_dir.join("items/wraith_sword.toml");
        let text = fs::read_to_string(&item_path).expect("item file");
        fs::write(&item_path, format!("{text}\n# external change\n")).expect("modify tracked file");
    }
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, width as i32, height as i32);
    wait_for_open(&mut h, Duration::from_secs(30));
    Some((h, temp, hooks))
}

fn badge_text(h: &mut Harness<App>, panel: &str) -> Option<String> {
    let host = h.app().dock;
    h.ui()[host]
        .panel_badge(panel)
        .map(|badge| badge.text().to_owned())
}

#[test]
fn bottom_tab_badges_follow_problems_find_output_git_and_reset_on_close() {
    let Some((mut h, _temp, _hooks)) = save_badge_project("r3-badges-all", true, true, true) else {
        return;
    };
    let (errors, warnings, _) = crate::shell::problems::counts(h.app().problem_state.all());
    assert!(
        errors > 0 && warnings > 0,
        "fixture has errors and warnings"
    );
    let expected = (errors + warnings).to_string();
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::PROBLEMS_ID),
        Some(expected)
    );
    let host = h.app().dock;
    let badge = h.ui()[host]
        .panel_badge(crate::shell::dock::PROBLEMS_ID)
        .expect("problems badge");
    assert_eq!(badge.badge_kind(), bevel::BadgeKind::Error);
    let accessible = h
        .accessible(h.app().problems_panel)
        .expect("problems panel accessible");
    assert!(
        accessible.name.starts_with("Problems, ") && accessible.name.contains("error"),
        "problems accessible name carries counts: {:?}",
        accessible.name
    );

    // Find Results: matches of the last search, zero hides the badge.
    h.send(Msg::Find(crate::msg::FindMsg::QueryChanged(
        "Wraith".to_owned(),
    )));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        h.run_timers();
        let _ = h.render();
        if h.app().find.finished && !h.app().find.is_searching() {
            break;
        }
        assert!(Instant::now() < deadline, "find timed out");
    }
    let matches = h.app().find.results.len();
    assert!(matches > 0, "fixture finds Wraith Sword");
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::FIND_ID),
        Some(matches.to_string())
    );
    let find_accessible = h.accessible(h.app().find_panel).expect("find panel");
    assert!(
        find_accessible.name.starts_with("Find Results, ")
            && find_accessible.name.contains("match"),
        "find accessible name carries the match count: {:?}",
        find_accessible.name
    );
    h.send(Msg::Find(crate::msg::FindMsg::QueryChanged(
        "NoSuchThingAnywhere".to_owned(),
    )));
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        h.run_timers();
        let _ = h.render();
        if h.app().find.finished && !h.app().find.is_searching() {
            break;
        }
        assert!(Instant::now() < deadline, "second find timed out");
    }
    assert_eq!(badge_text(&mut h, crate::shell::dock::FIND_ID), None);

    // Output: the last build's errors and warnings.
    h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
        if h.app().build_state.output_counts.is_some() {
            break;
        }
        if Instant::now() >= deadline {
            let active = h.app().build_state.active_token;
            let output = h.app().output_lines.clone();
            let message = status_message_text(&mut h);
            panic!("build did not finish; active={active:?} output={output:?} status={message:?}");
        }
    }
    let (build_errors, build_warnings) = h.app().build_state.output_counts.unwrap();
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::OUTPUT_ID),
        Some((build_errors + build_warnings).to_string())
    );
    let output_badge = h.ui()[host]
        .panel_badge(crate::shell::dock::OUTPUT_ID)
        .expect("output badge");
    assert_eq!(
        output_badge.badge_kind(),
        if build_errors > 0 {
            bevel::BadgeKind::Error
        } else {
            bevel::BadgeKind::Warning
        }
    );

    // Git: changed files match the panel's rows after the status refresh.
    let deadline = Instant::now() + Duration::from_secs(20);
    while h.app().git.rows.is_empty() {
        assert!(Instant::now() < deadline, "git status did not refresh");
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    let changed = h.app().git.rows.len();
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::GIT_ID),
        Some(changed.to_string())
    );
    let git_accessible = h.accessible(h.app().git_panel).expect("git panel");
    assert!(
        git_accessible.name.starts_with("Git, ") && git_accessible.name.contains("changed file"),
        "git accessible name carries the file count: {:?}",
        git_accessible.name
    );

    // Closing the project clears every badge.
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    for panel in [
        crate::shell::dock::PROBLEMS_ID,
        crate::shell::dock::FIND_ID,
        crate::shell::dock::OUTPUT_ID,
        crate::shell::dock::GIT_ID,
    ] {
        assert_eq!(
            badge_text(&mut h, panel),
            None,
            "{panel} badge clears on close"
        );
    }
}

#[test]
fn problems_badge_turns_warning_when_there_are_no_errors_and_follows_edit_undo_save() {
    let Some((mut h, _temp, _hooks)) = save_badge_project("r3-badges-warning", false, true, false)
    else {
        return;
    };
    let (errors, warnings, _) = crate::shell::problems::counts(h.app().problem_state.all());
    assert_eq!(errors, 0, "fixture has no errors");
    assert!(warnings > 0, "fixture has a warning");
    let host = h.app().dock;
    let badge = h.ui()[host]
        .panel_badge(crate::shell::dock::PROBLEMS_ID)
        .expect("warning badge");
    assert_eq!(badge.badge_kind(), bevel::BadgeKind::Warning);
    assert_eq!(badge.text(), warnings.to_string());
    let accessible = h.accessible(h.app().problems_panel).expect("panel");
    assert!(
        accessible.name.contains(&format!("{warnings} warning")),
        "warning accessible name: {:?}",
        accessible.name
    );

    // A fixture with an error updates after an edit, undo and save.
    let Some((mut h, _temp2, _hooks2)) = save_badge_project("r3-badges-edit", true, false, false)
    else {
        return;
    };
    let before_errors = crate::shell::problems::counts(h.app().problem_state.all()).0;
    assert!(before_errors > 0);
    let doc = m47_v1_open_record(&mut h, "items", &Key::new("broken_blade").unwrap());
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Fixed Blade".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.run_timers_after(crate::shell::problems::VALIDATE_DEBOUNCE + Duration::from_millis(50));
    let _ = h.render();
    let (after_edit, _, _) = crate::shell::problems::counts(h.app().problem_state.all());
    assert!(
        after_edit < before_errors,
        "edit removes the error: {before_errors} -> {after_edit}"
    );
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::PROBLEMS_ID),
        (after_edit > 0).then(|| after_edit.to_string())
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.run_timers_after(crate::shell::problems::VALIDATE_DEBOUNCE + Duration::from_millis(50));
    let _ = h.render();
    let (after_undo, _, _) = crate::shell::problems::counts(h.app().problem_state.all());
    assert_eq!(after_undo, before_errors, "undo restores the problem");
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::PROBLEMS_ID),
        Some(after_undo.to_string())
    );
    h.send(Msg::Editor(EditorMsg::Str {
        doc: doc.clone(),
        path: FieldPath::new("name"),
        value: "Saved Blade".to_owned(),
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    h.run_timers_after(crate::shell::problems::VALIDATE_DEBOUNCE + Duration::from_millis(50));
    let _ = h.render();
    let (after_save, _, _) = crate::shell::problems::counts(h.app().problem_state.all());
    assert!(
        after_save < before_errors,
        "save keeps the fixed value: {after_save} vs {before_errors}"
    );
    assert_eq!(
        badge_text(&mut h, crate::shell::dock::PROBLEMS_ID),
        (after_save > 0).then(|| after_save.to_string())
    );
}

#[test]
fn a_question_mark_button_and_f1_open_the_keyboard_and_mouse_help() {
    let temp = TempDir::new("r3-help-button");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let _ = h.render();
    let _ = h.render();
    let help_button = h.app().help_button;
    assert_eq!(h.ui()[help_button].caption(), "?");
    let rect = h.widget_rect(help_button).expect("help button visible");
    assert!(
        rect.right() > 900,
        "help button sits at the right end: {rect:?}"
    );
    h.click_widget(help_button);
    let _ = h.render();
    let labels: Vec<String> = {
        let handles: Vec<Handle<Label>> = h
            .widgets::<Label>()
            .into_iter()
            .filter(|label| h.widget_rect(*label).is_some())
            .collect();
        handles
            .into_iter()
            .map(|label| h.ui()[label].caption().to_owned())
            .collect()
    };
    for expected in [
        "Keyboard Shortcuts",
        "Keyboard and Mouse",
        "Map Editor",
        "Graphics Library",
        "Paint Editor",
        "Frame Grid",
        "Quest Editor and Graph",
        "Help Pages",
    ] {
        assert!(
            labels.iter().any(|text| text == expected),
            "help dialog has {expected:?}: {labels:?}"
        );
    }
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.find::<Button<Msg>>("Close").is_none(), "Esc closes help");
    h.press_key(InputKey::F(1), Modifiers::NONE);
    let _ = h.render();
    assert!(
        h.find::<Button<Msg>>("Close").is_some(),
        "F1 opens the Keyboard and Mouse help"
    );
}

#[test]
fn r5_help_lists_every_quest_editor_key_and_fits_the_dialog() {
    let temp = TempDir::new("r5-help-keys");
    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), None);
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let _ = h.render();
    let help_button = h.app().help_button;
    h.click_widget(help_button);
    let _ = h.render();
    let mut labels = Vec::new();
    for label in h.widgets::<Label>() {
        if h.widget_rect(label).is_some() {
            labels.push(h.ui()[label].caption().to_owned());
        }
    }
    let quest = labels
        .iter()
        .find(|text| text.contains("Shift+F12") && text.contains("F2"))
        .unwrap_or_else(|| panic!("quest editor help body: {labels:?}"));
    for key in [
        "Ctrl+click",
        "right-click",
        "Ctrl+Space",
        "F12",
        "Shift+F12",
        "F2",
        "Ctrl+Enter",
        "Ctrl+.",
        "Ctrl+Shift+I",
    ] {
        assert!(
            quest.contains(key),
            "Quest Editor and Graph help names {key}: {quest:?}"
        );
    }
    assert!(
        labels
            .iter()
            .any(|text| text.contains("Shift+R Filled Rectangle")),
        "Paint Editor help names the filled rectangle shortcut: {labels:?}"
    );
    let scroll = h
        .widgets::<bevel::ScrollBox>()
        .into_iter()
        // The Start page behind the dialog has a scroll box of its own.
        .find(|scroll| h.ui().form_of(*scroll).is_some_and(|owner| owner != form))
        .expect("help dialog scroll box");
    let dialog = h.ui().form_of(scroll).expect("help dialog form");
    let client = h.form_client_rect(dialog).expect("help client");
    for (name, rect) in h.ui().form_child_rects(dialog) {
        assert!(
            rect.x >= 0
                && rect.y >= 0
                && rect.right() <= client.width
                && rect.bottom() <= client.height,
            "help dialog child {name:?} stays inside its client: {rect:?} in {client:?}"
        );
    }
    let scroll_rect = h.widget_rect(scroll).expect("help scroll box rect");
    let mut content_bottom = 0;
    let mut content_right = 0;
    for label in h.widgets::<Label>() {
        let Some(rect) = h.widget_rect(label) else {
            continue;
        };
        if h.ui().form_of(label) == Some(dialog)
            && rect.x >= scroll_rect.x
            && rect.x < scroll_rect.right()
            && rect.y >= scroll_rect.y
            && rect.y < scroll_rect.bottom()
        {
            content_bottom = content_bottom.max(rect.bottom());
            content_right = content_right.max(rect.right());
        }
    }
    assert!(
        content_bottom > scroll_rect.y + scroll_rect.height - 4,
        "help content is tall enough for the vertical scroll bar: bottom {content_bottom}, scroll {scroll_rect:?}"
    );
    let inner_right = scroll_rect.x + scroll_rect.width - 2 - 16;
    assert!(
        content_right <= inner_right,
        "help content leaves room for the vertical scroll bar without a horizontal one: content right {content_right}, inner right {inner_right}, scroll {scroll_rect:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
}

fn run_git(dir: &Path, gitconfig: &Path, args: &[&str]) {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", gitconfig)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "System Author")
        .env("GIT_AUTHOR_EMAIL", "system-author@example.test")
        .env("GIT_COMMITTER_NAME", "System Committer")
        .env("GIT_COMMITTER_EMAIL", "system-committer@example.test")
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn full_badge_project(
    label: &str,
    width: u32,
    height: u32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    fs::create_dir_all(&project_dir).expect("create project dir");
    import_tree_test_project_full(&server, &client_dir, &project_dir);

    // A real Git repository with three modified records, ignoring the rest of the fixture.
    let mut names: Vec<String> = fs::read_dir(project_dir.join("items"))
        .expect("list items")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "toml"))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert!(names.len() >= 3, "the full fixture has item records");
    names.truncate(3);
    let gitconfig = temp.path.join("gitconfig");
    fs::write(&gitconfig, "").expect("write empty git config");
    run_git(&project_dir, &gitconfig, &["init", "-b", "main"]);
    let mut exclude = String::from("*\n!items/\nitems/*\n");
    for name in &names {
        exclude.push_str(&format!("!items/{name}\n"));
    }
    fs::create_dir_all(project_dir.join(".git").join("info")).expect("create .git/info");
    fs::write(
        project_dir.join(".git").join("info").join("exclude"),
        exclude,
    )
    .expect("write .git/info/exclude");
    run_git(&project_dir, &gitconfig, &["add", "-A"]);
    run_git(&project_dir, &gitconfig, &["commit", "-m", "initial"]);
    for name in &names {
        let path = project_dir.join("items").join(name);
        let text = fs::read_to_string(&path).expect("read tracked item");
        fs::write(&path, format!("{text}\n# Changed outside EO Studio\n"))
            .expect("modify tracked item");
    }

    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    let form = h.app().form;
    h.ui().set_form_size(form, width as i32, height as i32);
    wait_for_open(&mut h, Duration::from_secs(60));
    Some((h, temp, hooks))
}

#[test]
fn r3_badges_real_full_project_warnings_and_autohide_screenshots() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            full_badge_project(&format!("r3-shell-badges-real-{width}"), width, height)
        else {
            return;
        };
        let (errors, warnings, _) = crate::shell::problems::counts(h.app().problem_state.all());
        assert_eq!(
            (errors, warnings),
            (22, 75),
            "the full test project fixture keeps its problem counts"
        );
        let host = h.app().dock;
        let git_panel = h.app().git_panel;
        h.ui().activate_panel(git_panel);
        let _ = h.render();

        // More than 99 search matches so Find Results shows the capped badge.
        h.send(Msg::Find(crate::msg::FindMsg::QueryChanged("e".to_owned())));
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            h.run_timers();
            let _ = h.render();
            if h.app().find.finished && !h.app().find.is_searching() {
                break;
            }
            assert!(Instant::now() < deadline, "full-project find timed out");
        }
        let matches = h.app().find.results.len();
        assert!(
            matches > 99,
            "the search has more than 99 matches: {matches}"
        );

        // A blocked build leaves the output counts on the Output badge.
        h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().build_state.output_counts.is_none() {
            let _ = h.wait_for_message(Duration::from_millis(50));
            let _ = h.render();
            assert!(
                Instant::now() < deadline,
                "full-project build did not finish"
            );
        }
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::BuildShowProblems,
        ));
        let _ = h.render();
        let deadline = Instant::now() + Duration::from_secs(20);
        while h.app().git.rows.len() < 3 {
            assert!(
                Instant::now() < deadline,
                "full-project git status timed out"
            );
            let _ = h.wait_for_message(Duration::from_millis(50));
            let _ = h.render();
        }
        let _ = h.render();
        let _ = h.render();

        let (errors, warnings, _) = crate::shell::problems::counts(h.app().problem_state.all());
        assert_eq!(
            badge_text(&mut h, crate::shell::dock::PROBLEMS_ID),
            Some((errors + warnings).to_string()),
            "Problems badge counts errors and warnings"
        );
        assert_eq!(
            badge_text(&mut h, crate::shell::dock::FIND_ID),
            Some(h.app().find.results.len().to_string()),
            "Find Results badge counts every match"
        );
        assert_eq!(
            badge_text(&mut h, crate::shell::dock::GIT_ID),
            Some("3".to_owned()),
            "Git badge counts the changed files"
        );
        assert!(
            badge_text(&mut h, crate::shell::dock::OUTPUT_ID).is_some(),
            "Output badge counts the last build's errors and warnings"
        );
        save_app_screenshot(&mut h, &format!("r3-shell-badges-real-{width}.png"));

        // The same full project with Git collapsed to its auto-hide tab and flyout open.
        let git_panel = h.app().git_panel;
        assert!(h.ui().set_panel_auto_hidden(git_panel, true));
        let _ = h.render();
        assert_eq!(
            h.ui()[host].panel_state(crate::shell::dock::GIT_ID),
            Some(bevel::DockPanelState::AutoHidden)
        );
        let tab = h.ui()[host]
            .auto_hide_rect(crate::shell::dock::GIT_ID)
            .expect("Git auto-hide tab");
        let host_rect = h.widget_rect(host).expect("dock host rect");
        h.click(Point::new(
            host_rect.x + tab.x + tab.width / 2,
            host_rect.y + tab.y + tab.height / 2,
        ));
        let _ = h.render();
        let _ = h.render();
        assert!(
            h.ui()[host].is_flyout_open(crate::shell::dock::GIT_ID),
            "the Git flyout is open in the auto-hidden screenshot"
        );
        save_app_screenshot(&mut h, &format!("r3-shell-badges-autohide-{width}.png"));
    }

    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks)) = save_badge_project_sized(
            &format!("r3-shell-badges-warnings-{width}"),
            false,
            true,
            false,
            width,
            height,
        ) else {
            return;
        };
        let (errors, warnings, _) = crate::shell::problems::counts(h.app().problem_state.all());
        assert_eq!(errors, 0, "the warnings-only fixture has no errors");
        assert!(warnings > 0, "the warnings-only fixture has warnings");
        let host = h.app().dock;
        let badge = h.ui()[host]
            .panel_badge(crate::shell::dock::PROBLEMS_ID)
            .expect("warning badge");
        assert_eq!(badge.badge_kind(), bevel::BadgeKind::Warning);
        assert_eq!(badge.text(), warnings.to_string());
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-shell-badges-warnings-{width}.png"));
    }
}

#[test]
fn r3_badges_and_keyboard_mouse_help_screenshots() {
    for (width, height) in [(1024u32, 768u32), (1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            save_badge_project_sized("r3-shell-shots", true, true, true, width, height)
        else {
            return;
        };
        let host = h.app().dock;
        let git_panel = h.app().git_panel;
        h.ui().activate_panel(git_panel);
        let _ = h.render();
        h.send(Msg::Find(crate::msg::FindMsg::QueryChanged(
            "Wraith".to_owned(),
        )));
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            h.run_timers();
            let _ = h.render();
            if h.app().find.finished && !h.app().find.is_searching() {
                break;
            }
            assert!(Instant::now() < deadline, "find timed out");
        }
        // A blocked build leaves the output counts on the Output badge; close its prompt.
        h.send(Msg::Menu(MenuMsg::BuildTarget("vanilla".to_owned())));
        let deadline = Instant::now() + Duration::from_secs(30);
        while h.app().build_state.output_counts.is_none() {
            let _ = h.wait_for_message(Duration::from_millis(50));
            let _ = h.render();
            assert!(Instant::now() < deadline, "build did not finish");
        }
        h.send(Msg::Work(
            crate::dialogs::messages::WorkMsg::BuildShowProblems,
        ));
        let _ = h.render();
        let _ = h.render();
        let pair = (
            badge_text(&mut h, crate::shell::dock::PROBLEMS_ID),
            badge_text(&mut h, crate::shell::dock::FIND_ID),
            badge_text(&mut h, crate::shell::dock::OUTPUT_ID),
            badge_text(&mut h, crate::shell::dock::GIT_ID),
        );
        assert!(
            pair.0.is_some() && pair.1.is_some() && pair.2.is_some() && pair.3.is_some(),
            "all four badges are visible in the {width}px screenshot: {pair:?}"
        );
        assert!(
            h.ui()[host]
                .panel_badge(crate::shell::dock::GIT_ID)
                .is_some()
        );
        save_app_screenshot(&mut h, &format!("r3-shell-badges-{width}.png"));
        h.send(Msg::Help(HelpMsg::Help));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r3-shell-keyboard-mouse-{width}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }
}
