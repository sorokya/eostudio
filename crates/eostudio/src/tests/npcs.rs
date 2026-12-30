use super::harness::*;

#[test]
fn record_editor_edits_npc_undo_redo_save_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping record_editor_edits_npc_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping record_editor_edits_npc_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let temp = TempDir::new("record-editor");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let npc_key = npc_with_drops(&initial_project).expect("a test NPC with drops");
    let target = RecordRef::new("npcs", npc_key.clone());
    let hp_path = FieldPath::new("hp");
    let drop_path = FieldPath::new("drops[0].drops[0].min_amount");
    let hp_old = match edit::value_at(&initial_project, &target, &hp_path).unwrap() {
        Value::Int(number) => number,
        other => panic!("hp is an int: {other:?}"),
    };
    let min_old = match edit::value_at(&initial_project, &target, &drop_path).unwrap() {
        Value::Int(number) => number,
        other => panic!("min_amount is an int: {other:?}"),
    };
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let status = h.app().status;
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));

    let (doc_id, hp_spin, drops_grid, scroll) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|d| d.key == doc)
            .expect("NPC document");
        let editor = document.editor.as_ref().expect("record editor");
        let hp_spin = match editor.fields.get(&hp_path) {
            Some(FieldBinding::IntSpin { widget }) => *widget,
            other => panic!("hp spin binding: {other:?}"),
        };
        let drops_grid = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid")
            .grid;
        (
            doc.panel_id(),
            hp_spin,
            drops_grid,
            editor.tab_scroll("Drops").unwrap_or(editor.scroll),
        )
    };
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));
    assert_eq!(h.ui()[dock].active_document_id(), Some(doc_id.as_str()));

    // Invalid grid input is kept in the cell with an inline red error and tooltip;
    // the stored record is not changed and does not become dirty.
    select_doc_tab(&mut h, &doc, "Drops");
    h.ui()[drops_grid].select(Some((0, 1)));
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.type_text("abc");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert_eq!(
        h.ui()[drops_grid].cell(0, 1),
        "abc",
        "typed invalid cell text stays in the cell"
    );
    assert_eq!(
        h.ui()[drops_grid].cell_color(0, 1),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "invalid cell is marked with the error color"
    );
    let cell_hint = h.ui()[drops_grid].cell_hint(0, 1).unwrap_or("").to_owned();
    assert!(
        cell_hint.contains("whole number"),
        "invalid cell tooltip gives the reason: {cell_hint}"
    );
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(min_old)
        );
    }
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Invalid value") && message.contains("whole number"),
        "status reason: {message}"
    );
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));

    // Change the NPC's hp through its spin field (Up/Down steps by one).
    let hp_new = if hp_old < 16_194_276 {
        hp_old + 1
    } else {
        hp_old - 1
    };
    let step_key = if hp_new > hp_old {
        InputKey::Up
    } else {
        InputKey::Down
    };
    select_doc_tab(&mut h, &doc, "Combat");
    h.focus_widget(hp_spin);
    h.press_key(step_key, Modifiers::NONE);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_new)
        );
    }

    // Change the drop's minimum amount through the grid cell editor.
    select_doc_tab(&mut h, &doc, "Drops");
    h.ui()[drops_grid].select(Some((0, 1)));
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.type_text("7");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(7)
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 1), "7");
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(caption.ends_with(" *"), "dirty caption: {caption}");

    // Keyboard undo/redo while the grid has focus acts on the active document.
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Char('z'), command_modifiers());
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_new)
        );
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(min_old)
        );
    }
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(7)
        );
    }

    // Edit > Undo (Alt+E, U) twice returns to the save point and clears the tab marker.
    for _ in 0..2 {
        h.press_key(InputKey::Char('e'), Modifiers::ALT);
        assert!(!h.menu_items().is_empty(), "Alt+E opens the Edit menu");
        h.press_key(InputKey::Char('u'), Modifiers::NONE);
        assert!(h.menu_items().is_empty(), "choosing Undo closes the menu");
    }
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_old)
        );
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(min_old)
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));
    assert!(
        !h.app().open.as_ref().unwrap().project.is_dirty(),
        "undo back to the save point clears the project dirty state"
    );
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "undo back to the save point clears the dirty caption: {caption}"
    );

    h.send(Msg::Menu(MenuMsg::Redo));
    h.send(Msg::Menu(MenuMsg::Redo));
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &hp_path).unwrap(),
            Value::Int(hp_new)
        );
        assert_eq!(
            edit::value_at(&open.project, &target, &drop_path).unwrap(),
            Value::Int(7)
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(true));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        caption.ends_with(" *"),
        "redo marks the dirty caption again: {caption}"
    );

    // Snapshot the open NPC editor to the review directory.
    h.ui()[scroll].scroll_to(Point::new(0, 0));
    let image = h.render();
    let scratch = review_dir();
    image
        .save_png(&scratch.join("a4-npc.png"))
        .expect("save NPC editor snapshot");

    // Ctrl+S saves only the changed NPC file.
    h.focus_widget(drops_grid);
    h.press_key(InputKey::Char('s'), command_modifiers());
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.is_dirty(), "save clears project dirtiness");
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc_id), Some(false));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(!caption.ends_with(" *"), "clean caption: {caption}");

    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(changed, vec![format!("npcs/{npc_key}.toml")]);

    // The saved file matches the canonical serialisation of the edited record.
    let mut expected = initial_project.clone();
    let mut refs = RefIndex::build(&expected);
    for (path, new) in [
        (hp_path.clone(), Value::Int(hp_new)),
        (drop_path.clone(), Value::Int(7)),
    ] {
        let old = edit::value_at(&expected, &target, &path).unwrap();
        let command = Command::SetValue {
            target: target.clone(),
            path,
            old,
            new,
        };
        command.validate(&expected).unwrap();
        command.apply(&mut expected, &mut refs).unwrap();
    }
    let schema = expected.schema("npcs").unwrap();
    let record = expected.tables["npcs"].get(&npc_key).unwrap();
    let attached_schemas: Vec<Schema> = expected
        .attached_schemas("npcs")
        .into_iter()
        .cloned()
        .collect();
    let attached_lists: Vec<(&Schema, &[Record])> = attached_schemas
        .iter()
        .map(|schema| {
            let records = expected
                .attached
                .get(&schema.table)
                .and_then(|owners| owners.get(&npc_key))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            (schema, records)
        })
        .collect();
    let expected_text = record_to_toml(schema, record, &attached_lists);
    let actual_text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read NPC file");
    assert_eq!(actual_text, expected_text);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_open_item_editor() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_open_item_editor: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping perf_open_item_editor: client test data is missing");
        return;
    };
    let temp = TempDir::new("perf-open-item");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let item_key = h
        .app()
        .open
        .as_ref()
        .expect("project open")
        .project
        .tables
        .get("items")
        .and_then(|items| items.keys().next())
        .expect("an item record")
        .clone();
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    let start = Instant::now();
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let elapsed = start.elapsed();
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.open && document.key == item_doc),
        "the item editor opens"
    );
    perf_budget(
        "opening an item editor",
        elapsed.as_secs_f64() * 1000.0,
        100.0,
        true,
    );
}

#[test]
fn acceptance_drop_item_picker_follow_undo_redo_save_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping acceptance_drop_item_picker_follow_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping acceptance_drop_item_picker_follow_undo_redo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("acceptance-drops");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let (npc_key, npc_name, npc_filter) = npc_with_drops_and_goto_filter(&initial_project)
        .expect("a test NPC with drops and a unique Go to name filter");
    let npc_target = RecordRef::new("npcs", npc_key.clone());
    let drops_path = FieldPath::new("drops[0].drops");
    let drop_path = FieldPath::new("drops[0].drops[0].item_id");
    let old_value = edit::value_at(&initial_project, &npc_target, &drop_path).unwrap();
    let old_item_key = match &old_value {
        Value::Ref(RefValue::Key(key)) => key.clone(),
        other => panic!("the first drop's item is a key: {other:?}"),
    };
    let old_item_name = {
        let record = initial_project
            .tables
            .get("items")
            .and_then(|items| items.get(&old_item_key))
            .expect("old drop item record");
        match record.get("name") {
            Some(Value::Str(name)) => name.clone(),
            _ => old_item_key.as_str().to_owned(),
        }
    };
    let picker_target = unique_item_picker_target(&initial_project, &old_item_key);
    let icon_keys = drop_item_icon_keys(&initial_project, &npc_target);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };

    // Keyboard only from here on: Ctrl+, opens Go to anything; typing part of the NPC's
    // name filters it and Enter opens the NPC document.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    assert!(h.app().search_state.open, "Ctrl+, opens Go to anything");
    let goto_pick = h.app().search_state.pick;
    assert!(h.ui()[goto_pick].is_open());
    h.type_text(&npc_filter);
    assert_eq!(h.ui()[goto_pick].filter(), npc_filter);
    let selected = h.ui()[goto_pick]
        .selected()
        .expect("the unique NPC name has a selected match");
    let selected_entry = h
        .app()
        .search_state
        .entry_at_row(selected)
        .expect("the selected row is an entry");
    assert_eq!(
        h.app().search_state.entries[selected_entry].doc.as_ref(),
        Some(&npc_doc),
        "Go to filter {npc_filter:?} selects {npc_name}"
    );
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[goto_pick].is_open(), "picking closes the picker");
    assert!(!h.app().search_state.open);
    let (npc_panel_id, drops_grid, name_edit) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.open && document.key == npc_doc)
            .expect("the picked NPC document opens");
        let editor = document.editor.as_ref().expect("record editor");
        let name_edit = match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("NPC name binding: {other:?}"),
        };
        (
            npc_doc.panel_id(),
            editor.grids.get(&drops_path).expect("drops grid").grid,
            name_edit,
        )
    };
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(npc_panel_id.as_str())
    );
    assert!(
        h.has_focus(name_edit),
        "opening the NPC focuses its first field"
    );

    // The drops grid lives on the Drops tab; selecting it and focusing the grid keeps the
    // grid inside the tab's scroll viewport.
    select_doc_tab(&mut h, &npc_doc, "Drops");
    let scroll = doc_tab_scroll(&h, &npc_doc, "Drops");
    h.focus_widget(drops_grid);
    assert!(h.has_focus(drops_grid), "the drops grid takes focus");
    {
        let scroll_rect = h.widget_rect(scroll).expect("form scroll box is visible");
        let grid_rect = h.widget_rect(drops_grid).expect("drops grid is visible");
        assert!(
            grid_rect.y >= scroll_rect.y && grid_rect.bottom() <= scroll_rect.bottom(),
            "the focused drops grid is inside the scroll viewport: {grid_rect:?} in {scroll_rect:?}"
        );
    }

    // Move to the first drop's item cell with the keyboard.
    h.press_key(InputKey::Home, Modifiers::CTRL);
    assert_eq!(
        h.ui()[drops_grid].caret(),
        Some((0, 0)),
        "Ctrl+Home selects the first drop's item cell"
    );
    assert_eq!(h.ui()[drops_grid].cell(0, 0), old_item_name);

    // Wait for the item icons, then open the picker on the item cell with F2
    // (Alt+Down moves the selected rows in a grid).
    wait_for_grid_icons(&mut h, drops_grid, &icon_keys);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "F2 opens the picker");
    let snapshot = review_dir().join("a7-drops.png");
    h.render()
        .save_png(&snapshot)
        .expect("save the drops grid picker snapshot");

    // Type part of another item's name; Enter picks it and changes the drop.
    h.type_text(&picker_target.filter);
    assert_eq!(h.ui()[pick].filter(), picker_target.filter);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open(), "picking closes the picker");
    assert!(
        h.has_focus(drops_grid),
        "picking returns focus to the drops grid"
    );
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &npc_target, &drop_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 0), picker_target.name);
    assert_eq!(
        h.ui()[dock].is_panel_dirty(&npc_panel_id),
        Some(true),
        "changing a drop marks the NPC document dirty"
    );

    // F2 opens the picker on the cell; cancelling returns focus to the grid; typing a
    // character opens it pre-filtered; Esc returns focus to the grid again.
    h.press_key(InputKey::F(2), Modifiers::NONE);
    assert!(
        h.ui()[pick].is_open(),
        "F2 opens the picker on the ref cell"
    );
    assert_eq!(h.ui()[pick].filter(), "");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());
    assert!(h.has_focus(drops_grid), "Esc returns focus to the grid");
    let first_char = picker_target.filter.chars().next().expect("filter char");
    h.press_key(InputKey::Char(first_char), Modifiers::NONE);
    assert!(
        h.ui()[pick].is_open(),
        "typing on the cell opens the picker"
    );
    assert_eq!(h.ui()[pick].filter(), first_char.to_string());
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());
    assert!(h.has_focus(drops_grid), "Esc returns focus to the grid");

    // F12 on the reference cell follows it and opens the item document.
    h.press_key(InputKey::F(12), Modifiers::NONE);
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: picker_target.key.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.open && document.key == item_doc),
        "F12 opens the referenced item document"
    );
    let item_panel_id = item_doc.panel_id();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(item_panel_id.as_str()),
        "the referenced item document becomes active"
    );

    // Ctrl+Tab switches back to the NPC document and restores the field/cell it had.
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(npc_panel_id.as_str()),
        "Ctrl+Tab returns to the NPC document"
    );
    assert!(
        h.has_focus(drops_grid),
        "Ctrl+Tab restores the remembered grid focus synchronously"
    );
    let _ = name_edit;

    // Ctrl+Z in the focused Edit reaches document undo (accelerators_first), and Ctrl+Y
    // reaches redo; check the grid after each.
    h.press_key(InputKey::Char('z'), command_modifiers());
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &npc_target, &drop_path).unwrap(),
            old_value
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 0), old_item_name);
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &npc_target, &drop_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[drops_grid].cell(0, 0), picker_target.name);
    h.press_key(InputKey::Char('s'), command_modifiers());
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    assert_eq!(h.ui()[dock].is_panel_dirty(&npc_panel_id), Some(false));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "clean caption after save: {caption}"
    );

    // Only the NPC's TOML changed on disk, and the drop now names the new item.
    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(changed, vec![format!("npcs/{npc_key}.toml")]);
    let text = fs::read_to_string(project_dir.join(format!("npcs/{npc_key}.toml")))
        .expect("read the saved NPC file");
    assert!(
        text.contains(&format!("item_id = \"{}\"", picker_target.key)),
        "the saved NPC drop points at {}:\n{text}",
        picker_target.key
    );
}

#[test]
fn f5_npc_drops_hints_talk_help_and_screenshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F5 NPC test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F5 NPC test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f5-npc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let drop_records = initial_project
        .attached
        .get("drops")
        .expect("drops attachment");
    let mut drop_candidates: Vec<(Key, Vec<i64>, i64)> = Vec::new();
    for (key, records) in drop_records {
        let Some(Value::List(rows)) = records.first().and_then(|record| record.get("drops")) else {
            continue;
        };
        let rates: Vec<i64> = rows
            .iter()
            .filter_map(|row| match row {
                Value::Struct(record) => match record.get("rate") {
                    Some(Value::Int(rate)) => Some(*rate),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if rates.is_empty() {
            continue;
        }
        let total: i64 = rates.iter().sum();
        drop_candidates.push((key.clone(), rates, total));
    }
    drop_candidates.sort_by_key(|(key, _, _)| key.as_str().to_owned());
    let high_total = drop_candidates
        .iter()
        .max_by_key(|(_, _, total)| *total)
        .filter(|(_, _, total)| *total > 64_000)
        .map(|(key, _, total)| (key.clone(), *total));
    let talk_key = initial_project.attached.get("talk").and_then(|talk| {
        talk.iter().find_map(|(key, records)| {
            let has_messages = records
                .first()
                .and_then(|record| record.get("messages"))
                .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
            has_messages.then(|| key.clone())
        })
    });
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let (npc_key, rates, total) = drop_candidates
        .iter()
        .find(|(key, rates, total)| {
            (2..=6).contains(&rates.len())
                && *total <= 64_000
                && npc_sprite_visible(&source, &project, key)
        })
        .cloned()
        .or_else(|| drop_candidates.first().cloned())
        .expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (sprites, visible) = npc_preview_state(&mut h, &doc);
    assert!(sprites > 0, "NPC preview scene has sprites after opening");
    assert!(visible, "NPC preview sprite is visible");
    select_doc_tab(&mut h, &doc, "Drops");
    let (sprites, visible) = npc_preview_state(&mut h, &doc);
    assert!(
        sprites > 0,
        "NPC preview scene still has sprites after switching tabs"
    );
    assert!(visible, "NPC preview still visible after switching tabs");
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 1200,
    }));
    let _ = h.render();
    let (sprites, visible) = npc_preview_state(&mut h, &doc);
    assert!(
        sprites > 0,
        "NPC preview scene still has sprites after resizing"
    );
    assert!(visible, "NPC preview still visible after resizing");
    h.send(Msg::Editor(EditorMsg::Resize {
        doc: doc.clone(),
        width: 850,
    }));
    let _ = h.render();

    let (initial_help, grid, columns, summary) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("NPC document");
        let editor = document.editor.as_ref().expect("NPC editor");
        let help = editor.help_text();
        let binding = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        (
            help,
            binding.grid,
            binding.columns.clone(),
            binding.summary.expect("drop total summary"),
        )
    };
    assert_eq!(
        initial_help,
        (String::new(), String::new()),
        "list tab help empty state is blank, not the duplicate explanation"
    );
    let columns_layout: Vec<(String, i32)> = h.ui()[grid]
        .columns()
        .iter()
        .map(|column| (column.caption().to_owned(), column.get_width()))
        .collect();
    for (caption, width) in columns_layout {
        let needed = h.ui().text_size(&caption, false).width;
        assert!(
            width >= needed + 8,
            "column caption {caption:?} fits: width {width}, text {needed}"
        );
    }
    let chance_index = columns
        .iter()
        .position(|column| column.label == "Chance")
        .expect("drops grid has a computed Chance column");
    let simulated_index = columns
        .iter()
        .position(|column| column.label == "Simulated")
        .expect("drops grid has a computed Simulated column");
    assert_eq!(
        chance_index + 1,
        simulated_index,
        "Simulated follows Chance"
    );
    assert_eq!(
        simulated_index + 1,
        columns.len(),
        "Simulated is the last column"
    );
    for (row, rate) in rates.iter().enumerate() {
        let expected = format!("{:.2}%", *rate as f64 * 100.0 / 64_000.0);
        assert_eq!(
            h.ui()[grid].cell(row, chance_index),
            expected,
            "row {row} chance"
        );
        assert_eq!(
            h.ui()[grid].cell(row, simulated_index),
            "\u{2014}",
            "before simulation row {row} has no simulated rate"
        );
    }
    let expected_total = format!("{:.2}%", total as f64 * 100.0 / 64_000.0);
    let summary_caption = h.ui()[summary].caption().to_owned();
    assert!(
        summary_caption.contains(&format!("Total drop chance: {expected_total}")),
        "drop total caption: {summary_caption}"
    );
    let drops_scroll = doc_tab_scroll(&h, &doc, "Drops");
    let scroll_rect = h
        .widget_rect(drops_scroll)
        .expect("Drops tab scroll box visible");
    let summary_rect = h.widget_rect(summary).expect("drop total summary visible");
    assert!(
        summary_rect.y >= scroll_rect.y + 2 && summary_rect.bottom() <= scroll_rect.bottom() - 2,
        "drop total label is fully inside the visible tab client area: {summary_rect:?} in {scroll_rect:?}"
    );
    h.ui()[drops_scroll].scroll_to(Point::new(0, 1000));
    assert_eq!(
        h.ui()[drops_scroll].position().y,
        0,
        "single Drops list tab needs no vertical scroll at 1100x720"
    );
    let _ = h.render();

    // A focused grid shows the selected column's schema field help, not the list help.
    let drops_path = FieldPath::new("drops[0].drops");
    let chance_index = columns
        .iter()
        .position(|column| column.label == "Chance")
        .expect("Chance column");
    h.ui()[grid].select(Some((0, chance_index)));
    focus_with_tab(&mut h, grid);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: drops_path.clone(),
        row: 0,
    }));
    let chance_help = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("NPC editor")
        .help_text();
    assert_eq!(chance_help.0, "Drops");
    assert!(
        chance_help.1.contains("Each time this NPC spawns"),
        "a focused grid with a computed column shows the list help: {chance_help:?}"
    );
    let rate_index = columns
        .iter()
        .position(|column| column.label == "Rate")
        .expect("Rate column");
    h.ui()[grid].select(Some((0, rate_index)));
    focus_with_tab(&mut h, grid);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: drops_path,
        row: 0,
    }));
    let (rate_title, rate_body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("NPC editor")
        .help_text();
    assert_eq!(rate_title, "Rate");
    assert!(
        rate_body.contains("Chance out of 64000"),
        "selected Rate column help: {rate_body}"
    );
    save_app_screenshot(&mut h, "f5-npc-drops.png");

    // "Simulate Drops" runs the server's deterministic roll and shows each
    // row's simulated percentage plus the nothing rate; it is view-only.
    let before_dirty = h.app().open.as_ref().expect("project").project.is_dirty();
    let simulate_button = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.widget_rect(*button).is_some() && h.ui()[*button].caption() == "Simulate Drops"
        })
        .expect("Simulate Drops button");
    h.click_widget(simulate_button);
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        h.app().open.as_ref().expect("project").project.is_dirty(),
        before_dirty,
        "simulation does not dirty the project"
    );
    let expected_sim = {
        let rows = match eostudio_core::edit::value_at(
            &initial_project,
            &RecordRef::new("npcs", npc_key.clone()),
            &FieldPath::new("drops[0].drops"),
        ) {
            Ok(Value::List(rows)) => rows,
            other => panic!("drops rows: {other:?}"),
        };
        let rules: Vec<eostudio_core::drops::DropRule> = rows
            .iter()
            .map(|row| {
                let Value::Struct(record) = row else {
                    panic!("drop row: {row:?}");
                };
                let number = |name: &str| match record.get(name) {
                    Some(Value::Int(value)) => *value,
                    _ => 0,
                };
                eostudio_core::drops::DropRule {
                    rate: number("rate"),
                    min_amount: number("min_amount"),
                    max_amount: number("max_amount"),
                }
            })
            .collect();
        eostudio_core::drops::simulate_drops(
            &rules,
            eostudio_core::drops::DEFAULT_SIMULATION_KILLS,
            eostudio_core::drops::DEFAULT_SIMULATION_SEED,
        )
    };
    let (grid, simulated_index, summary) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let binding = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid");
        (
            binding.grid,
            binding
                .columns
                .iter()
                .position(|column| column.label == "Simulated")
                .expect("Simulated column"),
            binding.summary.expect("summary"),
        )
    };
    for row in 0..expected_sim.hits.len() {
        let percent = format!("{:.2}%", expected_sim.row_percent(row));
        assert_eq!(
            h.ui()[grid].cell(row, simulated_index),
            percent,
            "row {row} simulated percentage"
        );
    }
    let summary = h.ui()[summary].caption().to_owned();
    assert!(
        summary.contains(&format!("Nothing: {:.2}%", expected_sim.nothing_percent())),
        "simulated nothing rate in summary: {summary}"
    );
    assert!(
        summary.contains("100,000 kills"),
        "summary names the simulated kill count: {summary}"
    );

    if let Some((high_key, high_total)) = high_total {
        let high_doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: high_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(high_doc.clone())));
        let _ = h.render();
        select_doc_tab(&mut h, &high_doc, "Drops");
        let caption = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == high_doc)
                .expect("high-total NPC document");
            let editor = document.editor.as_ref().expect("high-total editor");
            let summary = editor
                .grids
                .get(&FieldPath::new("drops[0].drops"))
                .and_then(|grid| grid.summary)
                .expect("high-total summary");
            h.ui()[summary].caption().to_owned()
        };
        let expected = format!("{:.2}%", high_total as f64 * 100.0 / 64_000.0);
        assert!(
            caption.contains(&expected) && !caption.contains("exceeds 100%"),
            "total caption without an over-100% warning: {caption}"
        );
    }

    if let Some(talk_key) = talk_key {
        let talk_doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: talk_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(talk_doc.clone())));
        let _ = h.render();
        select_doc_tab(&mut h, &talk_doc, "Talk");
        let rate_widget = {
            let document = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == talk_doc)
                .expect("talk NPC document");
            let editor = document.editor.as_ref().expect("talk editor");
            match editor.fields.get(&FieldPath::new("talk[0].rate")) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("talk rate binding: {other:?}"),
            }
        };
        focus_with_tab(&mut h, rate_widget);
        let (title, body) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == talk_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("talk editor")
            .help_text();
        assert_eq!(title, "Talk rate");
        assert!(body.contains("Chance 0-100"), "talk rate help body: {body}");
    }
}

#[test]
fn npc_preview_updates_on_graphic_edit_and_undo() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping NPC preview test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping NPC preview test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-npc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let (npc_key, old_graphic) = scan_npc_with_graphic(&project).expect("an NPC with a graphic id");
    let new_graphic = (1..=240)
        .find(|graphic| {
            *graphic != old_graphic
                && source
                    .size(BitmapRef::new(21, (40 * graphic + 61) as u32))
                    .is_some()
        })
        .expect("another NPC graphic bitmap");

    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    h.render();
    let (preview_viewport, initial_src) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("npc document");
        let editor = document.editor.as_ref().expect("editor");
        let preview = editor.preview.as_ref().expect("npc preview");
        let RecordPreview::Npc(npc) = preview else {
            panic!("npc table has an NPC preview");
        };
        assert_eq!(npc.state.borrow().graphic, old_graphic);
        let viewport = npc.viewport;
        let scene = h.ui()[viewport].renderer().scene();
        assert!(!scene.sprites.is_empty(), "NPC preview has a sprite");
        let npc_src = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == 21)
            .expect("NPC sprite in preview")
            .src;
        (viewport, npc_src)
    };
    assert_eq!(
        initial_src,
        BitmapRef::new(21, (40 * old_graphic + 61) as u32)
    );

    let npc_preview_src = |h: &mut Harness<App>| {
        h.ui()[preview_viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .find(|sprite| sprite.src.gfx == 21)
            .expect("NPC sprite in preview")
            .src
    };
    // Direction buttons rotate the sprite to the back sheet.
    h.send(Msg::Preview(PreviewMsg::NpcDirection {
        doc: doc.clone(),
        direction: Direction::Left,
    }));
    assert_eq!(
        npc_preview_src(&mut h),
        BitmapRef::new(21, (40 * old_graphic + 63) as u32)
    );
    h.send(Msg::Preview(PreviewMsg::NpcDirection {
        doc: doc.clone(),
        direction: Direction::Down,
    }));

    // Editing the graphic field updates the preview live.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("graphic_id"),
        value: new_graphic,
    }));
    assert_eq!(
        npc_preview_src(&mut h),
        BitmapRef::new(21, (40 * new_graphic + 61) as u32)
    );
    assert!(matches!(
        h.app().documents[0]
            .editor
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap(),
        RecordPreview::Npc(_)
    ));

    // Undo restores the graphic and the preview updates back.
    h.send(Msg::Menu(MenuMsg::Undo));
    {
        let open = h.app().open.as_ref().unwrap();
        let record = open.project.tables["npcs"].get(&npc_key).unwrap();
        assert_eq!(record.get("graphic_id"), Some(&Value::Int(old_graphic)));
    }
    assert_eq!(
        npc_preview_src(&mut h),
        BitmapRef::new(21, (40 * old_graphic + 61) as u32)
    );

    let scratch = review_dir();
    h.render()
        .save_png(&scratch.join("a9-npc.png"))
        .expect("save a9-npc.png");
}

#[test]
fn m46_r1_npc_preview_stands_on_iso_grid_and_screenshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m46_r1_npc_preview: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m46_r1_npc_preview: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-r1-npc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = m46_npc_with_graphic(&initial_project, 91).expect("NPC graphic 91");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let viewport = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let RecordPreview::Npc(preview) = editor.preview.as_ref().expect("NPC preview") else {
            panic!("NPC preview");
        };
        assert_eq!(preview.state.borrow().graphic, 91);
        preview.viewport
    };
    let scene = h.ui()[viewport].renderer().scene().clone();
    assert!(!scene.lines.is_empty(), "NPC preview has iso grid lines");
    let stage_anchor = crate::iso_stage::stage_anchor(150, 150);
    let tile = crate::iso_stage::ground_tile(&project, &source)
        .expect("a ground tile for the NPC preview");
    assert_ne!(tile, BitmapRef::new(3, 100));
    assert_eq!(
        source.size(tile),
        Some((64, 32)),
        "the NPC preview picks a single-frame ground tile, not an animated sheet"
    );
    assert!(
        source.pixels(tile).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        }),
        "the NPC ground tile has visible non-black pixels"
    );
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == tile && sprite.dst == stage_anchor),
        "ground tile is at the center-tile anchor"
    );
    assert_iso_fills_view(&scene, &source, 150, 150, "NPC preview");
    assert_character_on_centre_tile(
        &scene,
        &source,
        Some(tile),
        150,
        150,
        CentreTileAnchor::NpcFeet(91),
        "NPC preview",
    );
    let expected_npc = eostudio_render::npc_sprites(
        91,
        Direction::Down,
        eostudio_render::NpcAction::Stand,
        0,
        stage_anchor,
        None,
        &source,
    );
    assert!(!expected_npc.is_empty(), "NPC graphic 91 has sprites");
    assert!(
        scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 21 && sprite.dst == expected_npc[0].dst),
        "NPC sprite is anchored on the center tile as the map renderer places it"
    );
    let visible = scene.sprites.iter().any(|sprite| {
        source.pixels(sprite.src).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        })
    });
    assert!(visible, "NPC preview shows visible art");
    save_app_screenshot(&mut h, "m46-r1-npc.png");
}

#[test]
fn m46_r1_npc_checkbox_preserves_nonzero_and_toggles() {
    for preset in ["0.3.x", "0.0.28"] {
        let schema =
            eostudio_core::schema::presets::load_table(preset, "npcs").expect("NPC preset schema");
        for field_name in ["boss", "child"] {
            let field = schema.field(field_name).expect(field_name);
            assert!(matches!(
                field.ty,
                eostudio_core::schema::FieldType::Int { .. }
            ));
            assert_eq!(field.hints.tab.as_deref(), Some("General"));
        }
        let boss = schema.field("boss").expect("boss");
        assert_eq!(boss.hints.widget.as_deref(), Some("choice"));
        assert_eq!(
            boss.hints.labels,
            vec![
                "None".to_owned(),
                "Boss".to_owned(),
                "Boss (second rank icon)".to_owned()
            ]
        );
        let child = schema.field("child").expect("child");
        assert_eq!(child.hints.widget.as_deref(), Some("checkbox"));
        let type_field = schema.field("type").expect("type");
        let behavior = schema.field("behavior_id").expect("behavior_id");
        assert_eq!(type_field.hints.group.as_deref(), Some("General"));
        assert_eq!(type_field.hints.tab.as_deref(), Some("General"));
        assert_eq!(behavior.hints.group.as_deref(), Some("General"));
        assert_eq!(behavior.hints.tab.as_deref(), Some("General"));
        let mut general: Vec<(i64, &str)> = schema
            .fields
            .iter()
            .filter(|field| field.hints.tab.as_deref() == Some("General"))
            .map(|field| (field.hints.order.unwrap_or(i64::MAX), field.name.as_str()))
            .collect();
        general.sort();
        assert_eq!(
            &general[..2],
            &[(3, "type"), (4, "behavior_id")],
            "{preset} type and behavior id are together at the top of General"
        );
    }

    let temp = TempDir::new("m46-r1-checkbox");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Checkbox Test").expect("preset");
    let schema = project.schema("npcs").expect("npcs schema").clone();
    let mut record = eostudio_core::project::blank_record(&schema);
    record.insert("name".into(), Value::Str("Boss Test".into()));
    record.insert("graphic_id".into(), Value::Int(1));
    record.insert("boss".into(), Value::Int(2));
    record.insert("child".into(), Value::Int(1));
    let key = Key::new("boss_test").expect("key");
    project.insert_record("npcs", key.clone(), record.clone());
    project.save(&NativeFs, &root).expect("save project");
    let toml = record_to_toml(&schema, &record, &[]);
    assert!(toml.contains("boss = 2"), "{toml}");
    let (parsed, _) =
        eostudio_core::record::toml::record_from_toml(&schema, &toml, &[]).expect("parse record");
    assert_eq!(parsed["boss"], Value::Int(2));
    assert_eq!(parsed["child"], Value::Int(1));
    assert_eq!(record_to_toml(&schema, &parsed, &[]), toml);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let (boss_widget, child_widget, field_order) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let boss = match editor.fields.get(&FieldPath::new("boss")) {
            Some(FieldBinding::Choice { widget, .. }) => *widget,
            other => panic!("boss binding: {other:?}"),
        };
        let child = match editor.fields.get(&FieldPath::new("child")) {
            Some(FieldBinding::Checkbox { widget }) => *widget,
            other => panic!("child binding: {other:?}"),
        };
        (boss, child, editor.field_order.clone())
    };
    assert_eq!(
        h.ui()[boss_widget].text(),
        "Boss (second rank icon)",
        "boss = 2 shows the second-rank option"
    );
    assert_eq!(h.ui()[boss_widget].selection(), Some(2));
    assert!(h.ui()[child_widget].is_checked(), "child = 1 is checked");
    let index_of = |name: &str| {
        field_order
            .iter()
            .position(|path| path.as_str() == name)
            .unwrap_or_else(|| panic!("{name} in field order"))
    };
    assert!(index_of("type") < index_of("behavior_id"));
    assert!(
        !field_order.iter().any(|path| path.as_str() == "race"),
        "the unused reserved Race field stays hidden in the editor"
    );
    assert!(index_of("behavior_id") < index_of("boss"));
    assert!(index_of("boss") < index_of("child"));

    let target = RecordRef::new("npcs", key.clone());
    let value = |h: &Harness<App>, name: &str| {
        edit::value_at(
            &h.app().open.as_ref().expect("open").project,
            &target,
            &FieldPath::new(name),
        )
        .expect("field value")
    };
    assert_eq!(value(&h, "boss"), Value::Int(2));
    assert_eq!(value(&h, "child"), Value::Int(1));

    // Picking None writes 0; picking Boss writes 1. Merely opening or
    // refreshing the editor leaves a stored 2 untouched.
    for _ in 0..3 {
        let _ = h.render();
    }
    assert_eq!(value(&h, "boss"), Value::Int(2));
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("boss"),
        value: 0,
    }));
    let _ = h.render();
    assert_eq!(value(&h, "boss"), Value::Int(0));
    assert_eq!(value(&h, "child"), Value::Int(1));
    assert_eq!(h.ui()[boss_widget].text(), "None");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: doc.clone(),
        path: FieldPath::new("boss"),
        value: 1,
    }));
    let _ = h.render();
    assert_eq!(value(&h, "boss"), Value::Int(1));
    assert_eq!(h.ui()[boss_widget].text(), "Boss");
    h.focus_widget(child_widget);
    h.press_key(BevelKey::Space, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(value(&h, "child"), Value::Int(0));
    assert!(!h.ui()[child_widget].is_checked());
}

#[test]
fn m46_r1_npc_associations_and_talk_remain_reachable() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m46_r1_npc_associations: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m46_r1_npc_associations: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-r1-assoc");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let mappings = [
        ("Shop", "shops"),
        ("Inn", "inns"),
        ("Trainer", "skill_masters"),
        ("Quest", "quests"),
    ];
    let mut candidates = Vec::new();
    for (npc_type, table) in mappings {
        let found = initial_project.tables.get("npcs").and_then(|npcs| {
            npcs.iter().find_map(|(key, record)| {
                if !matches!(record.get("type"), Some(Value::Enum(kind)) if kind == npc_type) {
                    return None;
                }
                let Some(Value::Ref(RefValue::Key(target))) = record.get("behavior_id") else {
                    return None;
                };
                let exists = if table == "quests" {
                    initial_project.quests.contains_key(target)
                } else {
                    initial_project
                        .tables
                        .get(table)
                        .is_some_and(|records| records.contains_key(target))
                };
                exists.then(|| {
                    (
                        key.clone(),
                        target.clone(),
                        npc_type.to_owned(),
                        table.to_owned(),
                    )
                })
            })
        });
        if let Some(candidate) = found {
            candidates.push(candidate);
        }
    }
    assert_eq!(
        candidates.len(),
        mappings.len(),
        "the test data has a Shop, Inn, Trainer and Quest NPC with a live association"
    );
    let talk_key = initial_project
        .attached
        .get("talk")
        .and_then(|talk| {
            talk.iter().find_map(|(key, records)| {
                let has_messages = records
                    .first()
                    .and_then(|record| record.get("messages"))
                    .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()));
                has_messages.then(|| key.clone())
            })
        })
        .expect("an NPC with talk lines");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    for (npc_key, target_key, npc_type, table) in &candidates {
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        select_doc_tab(&mut h, &doc, "General");
        let (field, captions) = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .expect("NPC editor");
            let binding = editor
                .fields
                .get(&FieldPath::new("behavior_id"))
                .expect("behavior id field");
            let FieldBinding::Ref { field } = binding else {
                panic!("behavior id is a reference field: {binding:?}");
            };
            (field.clone(), editor.tab_captions())
        };
        assert!(
            captions.iter().any(|caption| caption == "General"),
            "{npc_type} NPC has General tab: {captions:?}"
        );
        assert_eq!(
            field.current_table().as_deref(),
            Some(table.as_str()),
            "{npc_type} NPC association points at {table}"
        );
        assert!(
            h.ui()[field.link].is_visible(),
            "{npc_type} association link is visible on General"
        );
        assert!(
            !h.ui()[field.link].caption().is_empty(),
            "{npc_type} association link has a caption"
        );
        // The association link opens the linked shop/inn/skill master/quest.
        h.click_widget(field.link);
        if table == "quests" {
            let target_doc = DocKey::Quest(target_key.clone());
            assert!(
                h.app()
                    .documents
                    .iter()
                    .any(|document| { document.key == target_doc && document.quest.is_some() }),
                "{npc_type} association link opens the quest editor for {target_doc:?}"
            );
        } else {
            let target_doc = DocKey::Record {
                table: (*table).to_owned(),
                key: target_key.clone(),
            };
            assert!(
                h.app()
                    .documents
                    .iter()
                    .any(|document| document.key == target_doc),
                "{npc_type} association link opens {target_doc:?}"
            );
        }
    }

    let talk_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: talk_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(talk_doc.clone())));
    let _ = h.render();
    let captions = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == talk_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("talk NPC editor");
        editor.tab_captions()
    };
    assert!(
        captions.iter().any(|caption| caption == "Talk"),
        "NPC with talk lines has a Talk tab: {captions:?}"
    );
    select_doc_tab(&mut h, &talk_doc, "Talk");
    let has_talk_fields = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == talk_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("talk NPC editor")
        .fields
        .contains_key(&FieldPath::new("talk[0].rate"));
    assert!(has_talk_fields, "the Talk tab shows the talk fields");
}

// ---------------------------------------------------------------------------
// M4.9 N: NPC icons fall back to the first visible walk/attack frame
// ---------------------------------------------------------------------------

#[test]
fn m49_n_npc_icons_use_representative_visible_frame() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m49_n npc icons: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m49_n npc icons: client test data is missing");
        return;
    };
    let temp = TempDir::new("m49-n-npc-icons");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let wraith_key =
        m46_npc_with_graphic(&initial_project, 171).expect("Ancient Wraith graphic 171");
    let wraith_record = initial_project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.get(&wraith_key))
        .expect("Ancient Wraith record")
        .clone();
    let drop_item_key = initial_project
        .attached
        .get("drops")
        .and_then(|owners| owners.get(&wraith_key))
        .and_then(|records| records.first())
        .and_then(|record| record.get("drops"))
        .and_then(|value| match value {
            Value::List(rows) => rows.first(),
            _ => None,
        })
        .and_then(|row| match row {
            Value::Struct(row) => match row.get("item_id") {
                Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
                _ => None,
            },
            _ => None,
        })
        .expect("Ancient Wraith has a drop item reference");

    // Add an NPC reference field to the real items table so a real record's
    // ref link, picker and Referenced-by list carry the Wraith icon.
    let schema_path = project_dir.join("schema/items.toml");
    let schema_source = fs::read_to_string(&schema_path).expect("items schema");
    let marker = "\n[layouts.";
    let insert_at = schema_source.find(marker).expect("items schema layouts");
    let extra_field = r#"

[[fields]]
name = "npc_ref"
type = "int"
min = 0
max = 64008
default = 0
roles = ["ref"]
ref = "npcs"
label = "NPC"
group = "General"
tab = "General"
help = "NPC reference for icon checks."
order = 999
"#;
    unshare_file(&schema_path);
    fs::write(
        &schema_path,
        format!(
            "{}{}{}",
            &schema_source[..insert_at],
            extra_field,
            &schema_source[insert_at..]
        ),
    )
    .expect("add NPC ref field to items schema");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::load(&NativeFs, &root).expect("reload project with NPC ref field");
    let mut item_record = project
        .tables
        .get("items")
        .and_then(|items| items.get(&drop_item_key))
        .expect("drop item record")
        .clone();
    item_record.insert(
        "npc_ref".into(),
        Value::Ref(RefValue::Key(wraith_key.clone())),
    );
    project.insert_record("items", drop_item_key.clone(), item_record);
    project
        .save(&NativeFs, &root)
        .expect("save project with NPC reference");
    drop(project);

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1400, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1400, 900);
    let _ = h.render();
    let _ = h.render();

    let project = (*h.app().open.as_ref().unwrap().project).clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let wraith_icon_key =
        record_icon(&initial_project, "npcs", &wraith_record).expect("Wraith icon key");
    assert_eq!(wraith_icon_key.gfx_file, "gfx021");
    assert_eq!(wraith_icon_key.resource_id, 6901);

    // Full-size tooltip/thumbnail spec uses the first visible walk/attack frame.
    let wraith_spec = crate::tooltips::record_image_spec(&project, &source, "npcs", &wraith_key)
        .expect("Ancient Wraith image spec");
    assert_eq!(wraith_spec.bitmap, BitmapRef::new(21, 6913));
    let wraith_tooltip = crate::gfx_preview::full_image(&wraith_spec, &source)
        .expect("Ancient Wraith tooltip image");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&wraith_tooltip),
        "Ancient Wraith tooltip image has visible pixels"
    );

    // Project tree: expand NPCs, wait for every tree thumbnail, and verify the
    // Ancient Wraith row holds a visible, non-generic icon.
    let tree = h.app().project_tree;
    let npcs_root = h.ui()[tree].find("table:npcs").expect("NPCs root");
    h.send(Msg::Tree(TreeMsg::Expand(npcs_root)));
    let wraith_node = {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let tree = h.app().project_tree;
            if let Some(node) = h.ui()[tree].find(&format!("record:npcs:{}", wraith_key.as_str())) {
                break node;
            }
            assert!(Instant::now() < deadline, "NPC rows did not materialise");
            let _ = h.wait_for_message(Duration::from_millis(30));
            let _ = h.render();
        }
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().tree.pending_count() > 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for tree thumbnails"
        );
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    w2_settle_thumbs(&mut h);
    let tree = h.app().project_tree;
    let wraith_icon_index = h.ui()[tree]
        .node_image(wraith_node)
        .expect("Ancient Wraith row icon");
    let tree_icon = h.ui()[tree]
        .image_list()
        .expect("tree image list")
        .get(wraith_icon_index)
        .expect("tree icon image")
        .clone();
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&tree_icon),
        "Ancient Wraith tree icon has visible pixels"
    );
    assert_ne!(
        tree_icon.rgba(),
        eostudio::table_icons::table_icon("npcs").rgba(),
        "tree icon is the NPC thumbnail, not the generic table icon"
    );
    let cached_tree_icon = h
        .app()
        .tree
        .cached_thumbnail(&wraith_icon_key)
        .expect("tree thumbnail cached under the stand frame key");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&cached_tree_icon),
        "tree thumbnail cache image is visible"
    );

    // Select Ancient Wraith so the tree scrolls to it, then capture it with
    // the NPCs section expanded. A pointer move over the tree syncs its scroll
    // range for the expanded rows before the programmatic selection.
    let _ = h.render();
    let tree = h.app().project_tree;
    let tree_rect = h.widget_rect(tree).expect("project tree visible");
    h.pointer_move(Point::new(tree_rect.x + 20, tree_rect.y + 20));
    let wraith_node = h.ui()[tree]
        .find(&format!("record:npcs:{}", wraith_key.as_str()))
        .expect("Ancient Wraith tree node");
    h.focus_widget(tree);
    h.ui()[tree].select(Some(wraith_node));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m49-n-project-tree.png");

    // A normal NPC stays on its standing frame (no extra frames decode for it).
    let normal = project
        .tables
        .get("npcs")
        .into_iter()
        .flat_map(|npcs| npcs.iter())
        .find_map(|(key, record)| {
            let Some(Value::Int(graphic)) = record.get("graphic_id") else {
                return None;
            };
            if *graphic == 171 {
                return None;
            }
            let base = eostudio_core::gfx_ids::npc_standing_frame(*graphic)?;
            let raw = source.pixels(BitmapRef::new(21, base))?;
            let visible = raw
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0);
            visible.then(|| (key.clone(), *graphic, base, record))
        })
        .expect("a normal NPC with a visible standing frame");
    let (normal_key, normal_graphic, normal_base, normal_record) = normal;
    assert_eq!(
        record_icon(&project, "npcs", normal_record)
            .expect("normal NPC icon key")
            .resource_id,
        normal_base
    );
    let (chosen_bitmap, normal_image) =
        crate::gfx_preview::npc_representative_frame_image(&source, normal_graphic)
            .expect("normal NPC representative frame");
    assert_eq!(
        chosen_bitmap,
        BitmapRef::new(21, normal_base),
        "normal NPC icon remains its standing frame"
    );
    assert!(crate::gfx_preview::image_has_visible_pixels(&normal_image));
    let normal_node = h.app().project_tree;
    let normal_node_id = h.ui()[normal_node]
        .find(&format!("record:npcs:{}", normal_key.as_str()))
        .expect("normal NPC tree node");
    let normal_index = h.ui()[normal_node]
        .node_image(normal_node_id)
        .expect("normal NPC row icon");
    let normal_tree_icon = h.ui()[normal_node]
        .image_list()
        .expect("tree images")
        .get(normal_index)
        .expect("normal NPC icon image")
        .clone();
    assert!(crate::gfx_preview::image_has_visible_pixels(
        &normal_tree_icon
    ));

    // Open the item with the custom NPC reference: the ref link and
    // Referenced-by row for Ancient Wraith's drop attachment get a visible icon.
    let item_doc = m47_v1_open_record(&mut h, "items", &drop_item_key);
    select_doc_tab(&mut h, &item_doc, "General");
    let ref_field = ref_field_binding(h.app(), &item_doc, &FieldPath::new("npc_ref"));
    let ref_scroll = doc_tab_scroll(&h, &item_doc, "General");
    scroll_field_into_view(&mut h, ref_scroll, ref_field.focus);
    assert_eq!(
        h.ui()[ref_field.link].caption(),
        "Ancient Wraith",
        "ref link caption names the NPC"
    );
    let wait_ref_icon = |h: &mut Harness<App>| {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let ready = h
                .app()
                .ref_ui
                .service
                .as_ref()
                .is_some_and(|service| service.get(&wraith_icon_key).is_some());
            if ready {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the NPC ref icon"
            );
            let _ = h.wait_for_message(Duration::from_millis(50));
        }
        w2_settle_thumbs(h);
        let _ = h.render();
    };
    wait_ref_icon(&mut h);
    let ref_icon = h
        .app()
        .ref_ui
        .service
        .as_ref()
        .and_then(|service| service.get(&wraith_icon_key))
        .expect("ref icon image");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&ref_icon),
        "Ancient Wraith ref link icon has visible pixels"
    );
    assert_ne!(
        ref_icon.rgba(),
        eostudio::table_icons::table_icon("npcs").rgba(),
        "ref link icon is the NPC thumbnail, not the generic table icon"
    );

    // Referenced-by row: opening this item lists Ancient Wraith's drop
    // attachment with the NPC icon.
    let editor = w2_editor(&h, &item_doc);
    let wraith_reference = editor
        .references
        .icon_keys
        .iter()
        .find(|(_, key)| *key == wraith_icon_key)
        .cloned()
        .expect("Referenced-by row for Ancient Wraith carries its icon key");
    assert!(
        h.ui()[wraith_reference.0]
            .caption()
            .contains("Ancient Wraith"),
        "Referenced-by caption names Ancient Wraith: {}",
        h.ui()[wraith_reference.0].caption()
    );
    let referenced_icon = h
        .app()
        .ref_ui
        .service
        .as_ref()
        .and_then(|service| service.get(&wraith_icon_key))
        .expect("Referenced-by icon image");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&referenced_icon),
        "Ancient Wraith Referenced-by icon has visible pixels"
    );

    // Pick list: Alt+Down on the ref field opens the NPC picker filtered to
    // wraiths; Ancient Wraith's row carries the same visible icon.
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the NPC picker");
    h.type_text("wraith");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("picker entries")
        .to_vec();
    let wraith_row = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&wraith_key))
        .expect("picker lists Ancient Wraith");
    assert_eq!(
        entries[wraith_row].icon_key.as_ref(),
        Some(&wraith_icon_key),
        "picker row carries the NPC icon key"
    );
    let visible_picker_keys: Vec<ThumbKey> = entries
        .iter()
        .filter(|entry| {
            entry
                .key
                .as_ref()
                .is_some_and(|key| key.as_str().contains("wraith"))
        })
        .filter_map(|entry| entry.icon_key.clone())
        .collect();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ready = h.app().ref_ui.service.as_ref().is_some_and(|service| {
            visible_picker_keys
                .iter()
                .all(|key| service.get(key).is_some())
        });
        if ready {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for picker icons"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
    }
    w2_settle_thumbs(&mut h);
    let picker_icon = h
        .app()
        .ref_ui
        .service
        .as_ref()
        .and_then(|service| service.get(&wraith_icon_key))
        .expect("picker icon image");
    assert!(
        crate::gfx_preview::image_has_visible_pixels(&picker_icon),
        "Ancient Wraith pick list icon has visible pixels"
    );
    h.ui()[pick].select(Some(wraith_row));
    let _ = h.render();
    save_app_screenshot(&mut h, "m49-n-ref-picker.png");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // The NPC preview falls back to the first visible frame for Ancient Wraith
    // and draws it translucent, the way the client draws its wraith graphics.
    let wraith_doc = m47_v1_open_record(&mut h, "npcs", &wraith_key);
    let _ = h.render();
    let wraith_viewport = {
        let editor = w2_editor(&h, &wraith_doc);
        let RecordPreview::Npc(preview) = editor.preview.as_ref().expect("NPC preview") else {
            panic!("NPC preview");
        };
        preview.viewport
    };
    let scene = h.ui()[wraith_viewport].renderer().scene().clone();
    let npc_sprites: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src.gfx == 21)
        .collect();
    assert!(
        !npc_sprites.is_empty(),
        "Ancient Wraith preview has a fallback sprite"
    );
    assert_eq!(npc_sprites[0].src, BitmapRef::new(21, 6913));
    assert_eq!(
        npc_sprites[0].blend,
        Blend::Alpha(eostudio_render::NPC_PREVIEW_TRANSLUCENT_ALPHA)
    );
    let preview_visible = npc_sprites.iter().any(|sprite| {
        source.pixels(sprite.src).is_some_and(|image| {
            image
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        })
    });
    assert!(
        preview_visible,
        "Ancient Wraith preview shows its first visible frame"
    );
}

#[test]
fn r5_drops_and_talk_hide_the_empty_help_strip() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-empty-help-strip", 1024, 768)
    else {
        eprintln!("skipping r5_drops_and_talk_hide_the_empty_help_strip: test data missing");
        return;
    };
    let npc_key = u1_find_npc_with_drops_and_talk(&project)
        .or_else(|| npc_with_drops(&project))
        .expect("an NPC with drops");
    let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    for (tab, grid_path) in [("Drops", "drops[0].drops"), ("Talk", "talk[0].talk")] {
        if !m47_v1_select_tab(&mut h, &doc, tab) {
            continue;
        }
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(&h, &doc);
        let root = h.widget_rect(editor.root).expect("editor root");
        let scroll = h.widget_rect(editor.scroll).expect("tab body");
        assert!(
            h.widget_rect(editor.help_pane).is_none(),
            "{tab}: the empty help strip takes no space"
        );
        assert!(
            (scroll.bottom() - root.bottom()).abs() <= 4,
            "{tab}: the tab body extends to the bottom of the editor: scroll {scroll:?}, root {root:?}"
        );
        if let Some(grid) = editor.grids.get(&FieldPath::new(grid_path)).map(|g| g.grid) {
            h.focus_widget(grid);
            let _ = h.render();
            let _ = h.render();
            let editor = w2_editor(&h, &doc);
            let help = h
                .widget_rect(editor.help_pane)
                .expect("help strip appears on focus");
            assert!(help.height > 0, "{tab}: focused grid shows its help strip");
            assert!(
                help.bottom() <= root.bottom() + 1,
                "{tab}: the help strip appears inside the editor: {help:?} in {root:?}"
            );
        }
        // Leaving focus on the tab control returns to the empty help state.
        if let Some(pages) = editor.pages {
            h.focus_widget(pages);
            let _ = h.render();
            let _ = h.render();
            assert!(
                h.widget_rect(w2_editor(&h, &doc).help_pane).is_none(),
                "{tab}: the help strip hides again when nothing has help"
            );
        }
    }
}

#[test]
fn w1_npc_drops_layout_simulation_and_name_column_at_both_sizes() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("w1-npc-drops-{size}"), width, height)
        else {
            eprintln!("skipping w1_npc_drops_layout: test data is missing");
            return;
        };
        let npc_key = u1_find_npc_with_drops_and_talk(&project)
            .or_else(|| npc_with_drops(&project))
            .expect("an NPC with drops");
        let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
        w2_settle_thumbs(&mut h);
        select_doc_tab(&mut h, &doc, "Drops");
        w2_scroll_top(&mut h, &doc);
        let _ = h.render();
        assert_editor_layout_fits(&mut h, &doc, &format!("NPC drops {size}"));

        // One clear drop explanation, never the old contradicting pair.
        let doc_panel = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .map(|document| document.panel)
            .expect("NPC document panel");
        let panel_rect = h.widget_rect(doc_panel).expect("NPC panel visible");
        let mut labels = Vec::new();
        for label in h.widgets::<Label>() {
            let inside = h
                .widget_rect(label)
                .is_some_and(|rect| rect.x >= panel_rect.x && rect.right() <= panel_rect.right());
            if h.ui()[label].is_visible() && inside {
                labels.push(h.ui()[label].caption().to_owned());
            }
        }
        assert!(
            !labels.iter().any(|text| text.contains("Drop rows rolled")),
            "{size}: old drop explanation is gone: {labels:?}"
        );
        assert_eq!(
            labels
                .iter()
                .filter(|text| text.contains("Each time this NPC spawns"))
                .count(),
            0,
            "{size}: the drops help paragraph moved from above the grid to the help strip"
        );

        let simulate = h
            .widgets::<Button<Msg>>()
            .into_iter()
            .find(|button| {
                h.widget_rect(*button).is_some() && h.ui()[*button].caption() == "Simulate Drops"
            })
            .expect("Simulate Drops button");
        let simulate_rect = h.widget_rect(simulate).expect("Simulate button rect");
        let scroll = w2_editor(&h, &doc).scroll;
        let scroll_rect = h.widget_rect(scroll).expect("drops scroll visible");
        assert!(
            simulate_rect.y >= scroll_rect.y && simulate_rect.bottom() <= scroll_rect.bottom(),
            "{size}: Simulate Drops is visible above the help strip: {simulate_rect:?} in {scroll_rect:?}"
        );
        h.click_widget(simulate);
        let _ = h.render();
        let _ = h.render();
        assert_editor_layout_fits(&mut h, &doc, &format!("NPC drops simulated {size}"));

        let editor = w2_editor(&h, &doc);
        let grid = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid")
            .grid;
        let grid_rect = h.widget_rect(grid).expect("drops grid visible");
        let summary = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .and_then(|grid| grid.summary)
            .expect("drops summary");
        let summary_rect = h.widget_rect(summary).expect("drops summary visible");
        assert!(
            summary_rect.y >= grid_rect.bottom() && summary_rect.bottom() <= scroll_rect.bottom(),
            "{size}: simulated results and summary stay visible: grid={grid_rect:?} summary={summary_rect:?} scroll={scroll_rect:?}"
        );
        assert!(
            h.ui()[summary].caption().contains("Nothing:")
                && h.ui()[summary].caption().contains("100,000 kills"),
            "{size}: simulation shows the Nothing rate and kill count: {}",
            h.ui()[summary].caption()
        );
        let widths: Vec<i32> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.get_width())
            .collect();
        assert!(widths.len() > 1, "{size}: drops grid has several columns");
        let name_width = widths[0];
        for (index, width) in widths.iter().enumerate().skip(1) {
            assert!(
                name_width >= *width,
                "{size}: Item name column {name_width} is at least as wide as column {index} ({width}): {widths:?}"
            );
        }
        // The stretched columns fill the grid width, with no empty filler column.
        let metrics = h.ui().theme_metrics();
        let border = metrics.field_border.max(0) * 2;
        let inner_h = (grid_rect.height - border).max(0);
        let rows = h.ui()[grid].rows() as i32;
        let vbar = rows * 24 > (inner_h - 24).max(0);
        let usable = grid_rect.width
            - border
            - if vbar {
                metrics.scrollbar_size.max(0)
            } else {
                0
            };
        let total: i32 = widths.iter().sum();
        assert!(
            total <= usable + 1,
            "{size}: drops columns take what they need without sideways scrolling: total={total} usable={usable} widths={widths:?}"
        );
        save_app_screenshot(&mut h, &format!("w1-layout-{size}-npc-drops.png"));
    }
}

#[test]
fn r3_quest_behaviour_number_without_a_quest_file_reads_plainly() {
    let temp = TempDir::new("r3-behavior-no-quest");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Behavior Test").expect("preset");
    let schema = project.schema("npcs").expect("npcs schema").clone();
    let mut record = eostudio_core::project::blank_record(&schema);
    record.insert("name".into(), Value::Str("Hermit".into()));
    record.insert("type".into(), Value::Enum("Quest".into()));
    record.insert(
        "behavior_id".into(),
        Value::Ref(eostudio_core::record::RefValue::Dangling(3)),
    );
    let key = Key::new("hermit").expect("key");
    project.insert_record("npcs", key.clone(), record);
    project.save(&NativeFs, &root).expect("save project");

    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    select_doc_tab(&mut h, &doc, "General");
    let field = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        match editor.fields.get(&FieldPath::new("behavior_id")) {
            Some(FieldBinding::Ref { field }) => field.clone(),
            other => panic!("behavior id is a reference field: {other:?}"),
        }
    };
    assert!(
        !h.ui()[field.broken].is_visible(),
        "a free quest behavior number is not a broken link"
    );
    assert!(
        h.ui()[field.none].is_visible(),
        "the plain behavior number is visible"
    );
    assert_eq!(
        h.ui()[field.none].caption(),
        "3 (no quest with this number)"
    );
}

#[test]
fn r7_npc_preview_representative_frame_uses_project_client_tables() {
    let Some((h, _temp, _hooks, project)) = g1_import_project("r7-npc-preview-tables") else {
        eprintln!(
            "skipping r7_npc_preview_representative_frame_uses_project_client_tables: test data is missing"
        );
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let graphic = project
        .tables
        .get("npcs")
        .into_iter()
        .flat_map(|npcs| npcs.iter())
        .find_map(|(_, record)| {
            let Some(Value::Int(graphic)) = record.get("graphic_id") else {
                return None;
            };
            if *graphic == 171 {
                return None;
            }
            let base = eostudio_core::gfx_ids::npc_standing_frame(*graphic)?;
            let raw = source.pixels(BitmapRef::new(21, base))?;
            let visible = raw
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0);
            visible.then_some(*graphic)
        })
        .expect("a normal NPC with a visible standing frame");
    let entry = gfx_lib::group_entries("gfx021", &project.gfx_ids("gfx021"))
        .into_iter()
        .find(|entry| i64::from(entry.id) == graphic)
        .expect("the NPC's graphics entry");
    let mut tables = project.client_tables.clone();
    tables.npc.retain(|row| i64::from(row.id) != graphic);
    source.set_client_tables(&tables);
    assert!(
        crate::gfx_preview::npc_representative_frame_image(&source, graphic).is_none(),
        "the NPC representative preview follows the project's drawing tables"
    );
    assert!(
        crate::gfx_preview::entry_keyed_image(&source, "gfx021", &entry).is_none(),
        "the graphics-library NPC preview follows the project's drawing tables"
    );
}
