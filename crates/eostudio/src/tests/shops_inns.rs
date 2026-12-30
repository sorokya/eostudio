use super::harness::*;

#[test]
fn shop_craft_slot_cells_edit_add_pick_undo_save_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping shop_craft_slot_cells_edit_add_pick_undo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping shop_craft_slot_cells_edit_add_pick_undo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("craft-slots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let crafts_path = FieldPath::new("crafts");
    let first_ingredient_path = FieldPath::new("crafts[0].ingredients[0].item_id");
    let (shop_key, _shop_name, existing_crafts) = initial_project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops.iter().find_map(|(key, record)| {
                let Some(Value::List(crafts)) = record.get("crafts") else {
                    return None;
                };
                if crafts.is_empty() {
                    return None;
                }
                let name = match record.get("name") {
                    Some(Value::Str(name)) if !name.trim().is_empty() => name.clone(),
                    _ => key.as_str().to_owned(),
                };
                Some((key.clone(), name, crafts.len()))
            })
        })
        .expect("a shop with at least one craft");
    let shop_ref = RecordRef::new("shops", shop_key.clone());
    let old_ingredient_key =
        match edit::value_at(&initial_project, &shop_ref, &first_ingredient_path).unwrap() {
            Value::Ref(RefValue::Key(key)) => key,
            other => panic!("first craft ingredient is an item reference: {other:?}"),
        };
    let old_ingredient_name = initial_project
        .tables
        .get("items")
        .and_then(|items| items.get(&old_ingredient_key))
        .and_then(|item| item.get("name"))
        .and_then(|value| match value {
            Value::Str(name) => Some(name.clone()),
            _ => None,
        })
        .expect("the first ingredient names an item");
    let picker_target = unique_item_picker_target(&initial_project, &old_ingredient_key);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1920, 1080);
    let _ = h.render();
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (panel_id, crafts_grid) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.open && document.key == doc)
            .expect("the shop document opens");
        let editor = document.editor.as_ref().expect("record editor");
        let crafts_grid = editor.grids.get(&crafts_path).expect("crafts grid").grid;
        (doc.panel_id(), crafts_grid)
    };
    let labels: Vec<String> = {
        let editor = w2_editor(&h, &doc);
        editor
            .grids
            .get(&crafts_path)
            .expect("crafts grid")
            .columns
            .iter()
            .map(|column| column.label.clone())
            .collect()
    };
    assert_eq!(labels[0], "Crafted item");
    assert_eq!(labels[1], "Ingredient 1");
    assert_eq!(labels[2], "\u{00d7}");
    assert_eq!(labels[7], "Ingredient 4");
    assert_eq!(labels[8], "\u{00d7}");
    assert_eq!(h.ui()[crafts_grid].cell(0, 1), old_ingredient_name);
    let first_amount = match edit::value_at(
        &initial_project,
        &shop_ref,
        &FieldPath::new("crafts[0].ingredients[0].amount"),
    )
    .unwrap()
    {
        Value::Int(amount) => amount.to_string(),
        other => panic!("first ingredient amount: {other:?}"),
    };
    assert_eq!(h.ui()[crafts_grid].cell(0, 2), first_amount);
    assert!(
        !w2_editor(&h, &doc)
            .grids
            .contains_key(&FieldPath::new("crafts[0].ingredients")),
        "the ingredients are slot columns, not a second grid"
    );
    let snapshot = review_dir().join("r3-shop-craft-slots.png");
    h.render()
        .save_png(&snapshot)
        .expect("save shop editor snapshot");

    // Add a new craft row (outer grid Add); its slots start empty and quiet.
    h.send(Msg::Editor(EditorMsg::AddRow {
        doc: doc.clone(),
        path: crafts_path.clone(),
    }));
    let outer_pick = h.app().ref_ui.picker.pick_list();
    if h.ui()[outer_pick].is_open() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }
    let new_craft_index = existing_crafts;
    let new_ingredient_cell_path =
        FieldPath::new(format!("crafts[{new_craft_index}].ingredients[0].item_id"));
    assert_eq!(
        h.ui()[crafts_grid].caret(),
        Some((new_craft_index, 0)),
        "the new craft row is selected"
    );
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 1), "");
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 2), "");

    // Change the new craft's first ingredient through the reference picker;
    // its amount becomes 1 in the same undo step.
    h.ui()[crafts_grid].select(Some((new_craft_index, 1)));
    h.focus_widget(crafts_grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "F2 opens the slot picker");
    h.type_text(&picker_target.filter);
    assert_eq!(h.ui()[pick].filter(), picker_target.filter);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open(), "picking closes the picker");
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(
        h.ui()[crafts_grid].cell(new_craft_index, 1),
        picker_target.name
    );
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 2), "1");

    // Undo and redo from the grid refresh the slot; undo again leaves the
    // added craft with empty slots, then save.
    h.focus_widget(crafts_grid);
    h.press_key(InputKey::Char('z'), command_modifiers());
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::None)
        );
    }
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 1), "");
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 2), "");
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(
        h.ui()[crafts_grid].cell(new_craft_index, 1),
        picker_target.name
    );
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 2), "1");
    h.press_key(InputKey::Char('z'), command_modifiers());
    assert_eq!(h.ui()[crafts_grid].cell(new_craft_index, 1), "");
    h.press_key(InputKey::Char('s'), command_modifiers());
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&panel_id), Some(false));

    // Only that shop's file changed on disk, and the added craft survived.
    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(changed, vec![format!("shops/{shop_key}.toml")]);
    let saved =
        Project::load(&NativeFs, &project_dir.to_string_lossy()).expect("load saved project");
    let crafts_after = match edit::value_at(&saved, &shop_ref, &crafts_path).unwrap() {
        Value::List(rows) => rows,
        other => panic!("crafts is a list: {other:?}"),
    };
    assert_eq!(crafts_after.len(), existing_crafts + 1);
    assert_eq!(
        edit::value_at(&saved, &shop_ref, &new_ingredient_cell_path).unwrap(),
        Value::Ref(RefValue::None)
    );
}

#[test]
fn shop_lists_use_tabs_on_narrow_windows_and_split_by_need_when_wide() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping shop_lists_use_tabs_on_narrow_windows: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping shop_lists_use_tabs_on_narrow_windows: client test data is missing");
        return;
    };
    let temp = TempDir::new("r3-shop-panel");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (shop_key, _) =
        u1_find_shop_with_trades_and_crafts(&project).expect("a shop with trades and crafts");
    let project_path = project_dir.clone();
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 768);
    let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    let _ = h.render();
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    assert!(
        editor.tab_captions().is_empty(),
        "shop page uses its own list tabs, not page tabs: {:?}",
        editor.tab_captions()
    );
    let section_captions: Vec<String> = editor.tab_layouts[0]
        .sections
        .iter()
        .map(|section| section.caption.clone())
        .collect();
    assert_eq!(section_captions.len(), 2);
    assert!(section_captions[0].starts_with("Trades ("));
    assert!(section_captions[1].starts_with("Crafts ("));
    let count_of = |field: &str| match project
        .tables
        .get("shops")
        .and_then(|shops| shops.get(&shop_key))
        .and_then(|record| record.get(field))
    {
        Some(Value::List(rows)) => rows.len(),
        _ => 0,
    };
    assert_eq!(
        section_captions[0],
        format!("Trades ({})", count_of("trades"))
    );
    assert_eq!(
        section_captions[1],
        format!("Crafts ({})", count_of("crafts"))
    );
    let (scroll, trades, crafts, section_tabs) = {
        let editor = w2_editor(&h, &doc);
        (
            editor.scroll,
            editor
                .grids
                .get(&FieldPath::new("trades"))
                .expect("trades grid")
                .grid,
            editor
                .grids
                .get(&FieldPath::new("crafts"))
                .expect("crafts grid")
                .grid,
            editor.tab_layouts[0].section_tabs.expect("section tabs"),
        )
    };
    assert!(
        h.widget_rect(section_tabs).is_some(),
        "narrow windows show Trades and Crafts tabs"
    );
    let check_editor = |h: &mut Harness<App>, label: &str| {
        let editor = w2_editor(h, &doc);
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{label} shop layout violations: {violations:#?}"
        );
        let readability = editor.readability_violations(h.ui(), 120);
        assert!(
            readability.is_empty(),
            "{label} shop readability violations: {readability:#?}"
        );
    };
    check_editor(&mut h, "1024x768 trades");
    let trades_rect = h.widget_rect(trades).expect("trades grid visible at 1024");
    assert!(
        (trades_rect.height - 24) / 24 >= 8,
        "at 1024x768 at least 8 trade rows are visible: {trades_rect:?}"
    );
    assert!(
        h.widget_rect(crafts).is_none(),
        "crafts tab is inactive at first"
    );
    // The whole editor fits: scrolling the page does not move it.
    h.ui()[scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    assert_eq!(
        h.ui()[scroll].position().y,
        0,
        "no page scroll bar inside the list tab"
    );
    // Switching to the Crafts tab fills the editor with the recipe grid.
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: doc.clone(),
        tab: 0,
        section: 1,
    }));
    let _ = h.render();
    check_editor(&mut h, "1024x768 crafts");
    let crafts_rect = h
        .widget_rect(crafts)
        .expect("crafts grid visible after tab switch");
    assert!(
        h.widget_rect(trades).is_none(),
        "trades tab is inactive now"
    );
    assert_ne!(h.ui()[section_tabs].tab_index(), 0);
    assert_eq!(
        h.ui()[crafts].cols(),
        9,
        "craft row has the crafted item and four ingredient item/amount pairs"
    );
    assert!(
        (crafts_rect.height - 24) / 24 >= 8,
        "at 1024x768 at least 8 recipe rows are visible: {crafts_rect:?}"
    );
    let widths: i32 = h.ui()[crafts]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .sum();
    assert!(
        widths <= crafts_rect.width,
        "all recipe columns fit without sideways scrolling: {widths} <= {}",
        crafts_rect.width
    );
    assert_eq!(h.ui()[crafts].horizontal_offset(), 0);
    save_app_screenshot(&mut h, "r3-shop-tabs-1024.png");

    drop(h);
    set_startup_path_for_test(Some(project_path));
    let mut wide = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    while wide.app().open.is_none() {
        assert!(
            wide.wait_for_message(Duration::from_secs(30)),
            "project load"
        );
    }
    let wide_form = wide.app().form;
    wide.ui().set_form_size(wide_form, 1920, 1080);
    let _ = wide.render();
    let wide_doc = m47_v1_open_record(&mut wide, "shops", &shop_key);
    let _ = wide.render();
    let _ = wide.render();
    let wide_editor = w2_editor(&wide, &wide_doc);
    assert!(wide_editor.tab_captions().is_empty());
    let (trades_1920, crafts_1920) = (
        {
            let editor = w2_editor(&wide, &wide_doc);
            editor
                .grids
                .get(&FieldPath::new("trades"))
                .expect("trades grid")
                .grid
        },
        {
            let editor = w2_editor(&wide, &wide_doc);
            editor
                .grids
                .get(&FieldPath::new("crafts"))
                .expect("crafts grid")
                .grid
        },
    );
    check_editor_wide(&mut wide, &wide_doc, "1920x1080");
    let trades_rect = wide.widget_rect(trades_1920).expect("trades grid at 1920");
    let crafts_rect = wide.widget_rect(crafts_1920).expect("crafts grid at 1920");
    assert_eq!(trades_rect.y, crafts_rect.y, "both lists share one row");
    assert!(
        trades_rect.right() <= crafts_rect.x,
        "at 1920x1080 the shop lists sit side by side: {trades_rect:?} / {crafts_rect:?}"
    );
    assert!(
        crafts_rect.width > trades_rect.width,
        "the wider list takes more width: trades {trades_rect:?} vs crafts {crafts_rect:?}"
    );
    assert!(
        crafts_rect.width < (trades_rect.width + crafts_rect.width) * 3 / 4,
        "the split follows each list's need instead of halving: {trades_rect:?} / {crafts_rect:?}"
    );
    let section_tabs = w2_editor(&wide, &wide_doc).tab_layouts[0].section_tabs;
    if let Some(tabs) = section_tabs {
        assert!(
            wide.widget_rect(tabs).is_none(),
            "wide windows show the lists without tabs"
        );
    }
    save_app_screenshot(&mut wide, "r3-shop-side-by-side-1920.png");
}

fn check_editor_wide(h: &mut Harness<App>, doc: &DocKey, label: &str) {
    let editor = w2_editor(h, doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "{label} shop layout violations: {violations:#?}"
    );
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(
        readability.is_empty(),
        "{label} shop readability violations: {readability:#?}"
    );
    let scroll = editor.scroll;
    h.ui()[scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    assert_eq!(
        h.ui()[scroll].position().y,
        0,
        "{label}: no page scroll bar"
    );
}

#[test]
fn r5_shop_list_tab_has_no_empty_strip_below_tabs() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r5-shop-tab-strip", 1024, 768)
    else {
        eprintln!("skipping r5_shop_list_tab_has_no_empty_strip_below_tabs: test data missing");
        return;
    };
    let (shop_key, _) =
        u1_find_shop_with_trades_and_crafts(&project).expect("a shop with trades and crafts");
    let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    // Switching the tab strip re-lays both lists out as frameless pages.
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: doc.clone(),
        tab: 0,
        section: 1,
    }));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: doc.clone(),
        tab: 0,
        section: 0,
    }));
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let tabs = editor.tab_layouts[0]
        .section_tabs
        .expect("narrow shop page has section tabs");
    let grid = editor
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid")
        .grid;
    let tabs_rect = h.widget_rect(tabs).expect("section tabs visible");
    let grid_rect = h.widget_rect(grid).expect("trades grid visible");
    let scroll_rect = h.widget_rect(editor.scroll).expect("shop page visible");
    let metrics = h.ui().theme_metrics();
    let inset = metrics.tab_page_inset.max(0);
    let page_top = (metrics.tab_top + metrics.tab_height + inset + 1).max(0);
    let tab_strip_bottom = scroll_rect.y + page_top;
    assert!(tabs_rect.height > 0, "section tabs visible in the page");
    assert!(
        grid_rect.y - tab_strip_bottom <= 4,
        "the list starts directly under its tab strip, with no empty caption strip: tab strip bottom {tab_strip_bottom}, grid {grid_rect:?}, page {scroll_rect:?}"
    );
}

#[test]
fn r5_packed_record_header_grows_the_name_field() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-header-name-width", 1920, 1080)
    else {
        eprintln!("skipping r5_packed_record_header_grows_the_name_field: test data missing");
        return;
    };
    let shop_key = project
        .tables
        .get("shops")
        .and_then(|shops| shops.keys().next().cloned())
        .expect("a shop");
    let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let name = match editor.fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    let rect = h.widget_rect(name).expect("name field visible");
    assert!(
        (196..=240).contains(&rect.width),
        "the packed header row lets Name grow to about 220 px at 1920: {rect:?}"
    );
}

#[test]
fn r5_inn_map_and_coordinate_rows_are_even() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r5-inn-even-{size}"), width, height)
        else {
            eprintln!("skipping r5_inn_map_and_coordinate_rows_are_even: test data is missing");
            return;
        };
        let inn_key = u1_find_inn_with_map(&project).expect("an inn with a map");
        let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let editor = w2_editor(&h, &doc);
        let find_cell = |name: &str| {
            editor
                .tab_layouts
                .iter()
                .flat_map(|tab| tab.sections.iter())
                .flat_map(|section| section.items.iter())
                .find_map(|item| match item {
                    crate::editor::record::TabItem::Scalar(cell) if cell.field.name == name => {
                        Some(cell)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{size}: {name} cell"))
        };
        for (map_field, x_field) in [
            ("spawn_map", "spawn_x"),
            ("sleep_map", "sleep_x"),
            ("alternate_spawn_map", "alternate_spawn_x"),
        ] {
            let map_cell = find_cell(map_field);
            let pick = map_cell.coord_pick.expect("Pick on Map button");
            let link = map_cell.action_link.expect("Show on Map link");
            let spin = match editor.fields.get(&FieldPath::new(x_field)) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("{size}: {x_field} spin: {other:?}"),
            };
            let pick_rect = h.widget_rect(pick).expect("pick button visible");
            let link_rect = h.widget_rect(link).expect("link visible");
            let spin_rect = h.widget_rect(spin).expect("X spin visible");
            assert!(
                link_rect.x >= pick_rect.right() - 1
                    && link_rect.y >= pick_rect.y - 4
                    && link_rect.bottom() <= pick_rect.bottom() + 4,
                "{size}: Show on Map sits beside Pick on Map on the same row: pick {pick_rect:?}, link {link_rect:?}"
            );
            assert_eq!(
                spin_rect.y - pick_rect.y,
                26,
                "{size}: {map_field} and {x_field} rows are evenly spaced: map row {pick_rect:?}, coordinate row {spin_rect:?}"
            );
        }
    }
}

#[test]
fn w1_inn_coordinate_pairs_layout_fits_both_sizes_and_screenshots() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("w1-inn-{size}"), width, height)
        else {
            eprintln!("skipping w1_inn_layout: test data is missing");
            return;
        };
        let inn_key = u1_find_inn_with_map(&project).expect("an inn with a map");
        let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
        w2_settle_thumbs(&mut h);
        w2_scroll_top(&mut h, &doc);
        let _ = h.render();
        assert_editor_layout_fits(&mut h, &doc, &format!("inn {size}"));

        let editor = w2_editor(&h, &doc);
        for (x_name, y_name) in [
            ("spawn_x", "spawn_y"),
            ("sleep_x", "sleep_y"),
            ("alternate_spawn_x", "alternate_spawn_y"),
        ] {
            let x_widget = match editor.fields.get(&FieldPath::new(x_name)) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("{size}: {x_name} spin binding: {other:?}"),
            };
            let y_widget = match editor.fields.get(&FieldPath::new(y_name)) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("{size}: {y_name} spin binding: {other:?}"),
            };
            let x_rect = h.widget_rect(x_widget).expect("X spin visible");
            let y_rect = h.widget_rect(y_widget).expect("Y spin visible");
            assert_eq!(
                x_rect.y, y_rect.y,
                "{size}: coordinate pair {x_name}/{y_name} stays on one row: {x_rect:?} / {y_rect:?}"
            );
            assert!(
                y_rect.x > x_rect.x,
                "{size}: coordinate pair keeps X left of Y: {x_rect:?} / {y_rect:?}"
            );
        }
        for path in ["spawn_map", "sleep_map", "alternate_spawn_map"] {
            let field = ref_field_binding(h.app(), &doc, &FieldPath::new(path));
            assert_ref_picker_framed(&h, &field, &format!("{size} inn {path}"));
            if path == "alternate_spawn_map" {
                assert_eq!(
                    h.ui()[field.none].caption(),
                    "(none)",
                    "{size}: unset map reference uses plain (none) text"
                );
            }
        }
        save_app_screenshot(&mut h, &format!("w1-layout-{size}-inn.png"));
    }
}

#[test]
fn w1_shop_editor_layout_fits_both_sizes_and_screenshots() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("w1-shop-{size}"), width, height)
        else {
            eprintln!("skipping w1_shop_layout: test data is missing");
            return;
        };
        let (shop_key, _) =
            u1_find_shop_with_trades_and_crafts(&project).expect("a shop with trades and crafts");
        let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
        w2_settle_thumbs(&mut h);
        w2_scroll_top(&mut h, &doc);
        let _ = h.render();
        assert_editor_layout_fits(&mut h, &doc, &format!("shop {size}"));
        let editor = w2_editor(&h, &doc);
        let class_ref = ref_field_binding(h.app(), &doc, &FieldPath::new("class_requirement"));
        assert_ref_picker_framed(&h, &class_ref, &format!("{size} shop class requirement"));
        let scroll_rect = h.widget_rect(editor.scroll).expect("shop scroll visible");
        let check_grid = |h: &mut Harness<App>, path: &str| {
            let editor = w2_editor(h, &doc);
            let grid = editor
                .grids
                .get(&FieldPath::new(path))
                .unwrap_or_else(|| panic!("{size}: {path} grid"))
                .grid;
            let grid_rect = h.widget_rect(grid).expect("shop grid visible");
            assert!(
                grid_rect.x >= scroll_rect.x
                    && grid_rect.right() <= scroll_rect.right()
                    && grid_rect.y >= scroll_rect.y
                    && grid_rect.bottom() <= scroll_rect.bottom(),
                "{size}: {path} grid is inside the visible shop page: {grid_rect:?} in {scroll_rect:?}"
            );
        };
        check_grid(&mut h, "trades");
        if width <= 1024 {
            h.send(Msg::Editor(EditorMsg::SectionTab {
                doc: doc.clone(),
                tab: 0,
                section: 1,
            }));
            let _ = h.render();
            check_grid(&mut h, "crafts");
        } else {
            check_grid(&mut h, "crafts");
        }
        save_app_screenshot(&mut h, &format!("w1-layout-{size}-shop.png"));
    }
}

#[test]
fn r3_shop_witch_layout_rows_at_each_size_and_screenshots() {
    let mut button_offsets: Vec<(i32, i32)> = Vec::new();
    for (width, height) in [(1024, 768), (1366, 768), (1920, 1080)] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r3-shop-witch-{width}"), width, height)
        else {
            eprintln!("skipping r3_shop_witch_layout: test data is missing");
            return;
        };
        let key = Key::new("witch").expect("witch key");
        let witch = project
            .tables
            .get("shops")
            .and_then(|shops| shops.get(&key))
            .expect("Witch shop");
        let trades_count = match witch.get("trades") {
            Some(Value::List(rows)) => rows.len(),
            _ => 0,
        };
        let crafts_count = match witch.get("crafts") {
            Some(Value::List(rows)) => rows.len(),
            _ => 0,
        };
        assert!(
            trades_count >= 50 && crafts_count >= 12,
            "Witch fixture counts"
        );
        let doc = m47_v1_open_record(&mut h, "shops", &key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let editor = w2_editor(&h, &doc);
        let violations = editor.layout_violations(h.ui(), 4);
        assert!(
            violations.is_empty(),
            "{width}: shop layout violations: {violations:#?}"
        );
        let readability = editor.readability_violations(h.ui(), 120);
        assert!(
            readability.is_empty(),
            "{width}: shop readability violations: {readability:#?}"
        );
        let captions: Vec<String> = editor
            .tab_layouts
            .iter()
            .flat_map(|tab| tab.sections.iter().map(|section| section.caption.clone()))
            .collect();
        assert_eq!(
            captions,
            vec![
                format!("Trades ({trades_count})"),
                format!("Crafts ({crafts_count})"),
            ],
            "{width}: list counts in captions"
        );
        // The header fields sit in one compact row at every size.
        let field_rect = |h: &Harness<App>, doc: &DocKey, name: &str| -> bevel::Rect {
            let editor = w2_editor(h, doc);
            match editor.fields.get(&FieldPath::new(name)) {
                Some(FieldBinding::Str { widget }) => h.widget_rect(*widget),
                Some(FieldBinding::IntSpin { widget }) => h.widget_rect(*widget),
                Some(FieldBinding::Ref { field }) => h.widget_rect(field.frame),
                other => panic!("{name} binding: {other:?}"),
            }
            .unwrap_or_else(|| panic!("{name} field visible"))
        };
        let name_rect = field_rect(&h, &doc, "name");
        for field in ["min_level", "max_level", "class_requirement"] {
            let rect = field_rect(&h, &doc, field);
            assert_eq!(
                rect.y, name_rect.y,
                "{width}: header field {field} shares the compact row: {rect:?} vs {name_rect:?}"
            );
        }
        let min_level_rect = field_rect(&h, &doc, "min_level");
        assert!(
            min_level_rect.x - name_rect.right() <= 160,
            "{width}: header fields stay together from the left: Name {name_rect:?}, Minimum level {min_level_rect:?}"
        );
        let (scroll, trades, crafts, section_tabs, scroll_rect) = {
            let editor = w2_editor(&h, &doc);
            let scroll = editor.scroll;
            (
                scroll,
                editor
                    .grids
                    .get(&FieldPath::new("trades"))
                    .expect("trades grid")
                    .grid,
                editor
                    .grids
                    .get(&FieldPath::new("crafts"))
                    .expect("crafts grid")
                    .grid,
                editor.tab_layouts[0].section_tabs,
                h.widget_rect(scroll).expect("scroll visible"),
            )
        };
        // No page scroll bar when the list tab fits the editor.
        h.ui()[scroll].scroll_to(Point::new(0, 1000));
        let _ = h.render();
        assert_eq!(
            h.ui()[scroll].position().y,
            0,
            "{width}: no page scroll bar"
        );
        let visible_rows = |h: &mut Harness<App>, grid: bevel::Handle<Grid<Msg>>| -> i32 {
            let rect = h.widget_rect(grid).expect("grid visible");
            let border = h.ui().theme_metrics().field_border.max(0) * 2;
            (rect.height - border - 24) / 24
        };
        let check_buttons = |h: &mut Harness<App>, path: &str| -> (i32, i32) {
            let editor = w2_editor(h, &doc);
            let list_cell = editor.tab_layouts[0]
                .sections
                .iter()
                .find_map(|section| match section.items.first() {
                    Some(crate::editor::record::TabItem::List(cell))
                        if cell.path == FieldPath::new(path) =>
                    {
                        Some(cell)
                    }
                    _ => None,
                })
                .expect("list cell");
            let grid_rect = h.widget_rect(list_cell.grid).expect("grid visible");
            let add = list_cell.buttons[0];
            let add_rect = h.widget_rect(add).expect("Add button visible");
            assert!(
                add_rect.y > grid_rect.bottom() && add_rect.x >= grid_rect.x,
                "{width}: Add sits under the {path} grid: {add_rect:?} vs {grid_rect:?}"
            );
            (add_rect.y - grid_rect.bottom(), add_rect.x - grid_rect.x)
        };
        let narrow = width < 1600;
        if narrow {
            let tabs = section_tabs.expect("section tabs");
            assert!(
                h.widget_rect(tabs).is_some(),
                "{width}: narrow windows show Trades and Crafts tabs"
            );
            assert!(
                h.widget_rect(trades).is_some(),
                "{width}: Trades tab active"
            );
            assert!(
                visible_rows(&mut h, trades) >= 8,
                "{width}: at least 8 trade rows visible"
            );
            button_offsets.push(check_buttons(&mut h, "trades"));
            save_app_screenshot(&mut h, &format!("r3-shop-witch-{width}.png"));
            // The tabs are real keyboard controls: focus them and press Right.
            h.focus_widget(tabs);
            h.press_key(InputKey::Right, Modifiers::NONE);
            let _ = h.render();
            let editor = w2_editor(&h, &doc);
            let violations = editor.layout_violations(h.ui(), 4);
            assert!(
                violations.is_empty(),
                "{width}: crafts layout: {violations:#?}"
            );
            assert!(
                h.widget_rect(crafts).is_some(),
                "{width}: Crafts tab active"
            );
            assert!(
                h.widget_rect(trades).is_none(),
                "{width}: Trades tab hidden"
            );
            assert!(
                visible_rows(&mut h, crafts) >= 8,
                "{width}: at least 8 recipe rows visible: {:?}",
                h.widget_rect(crafts)
            );
            assert_eq!(h.ui()[crafts].cols(), 9);
            let clean_rect = h.widget_rect(crafts).expect("crafts grid");
            let metrics = h.ui().theme_metrics();
            let border = metrics.field_border.max(0) * 2;
            let rows = h.ui()[crafts].rows() as i32;
            let inner_h = (clean_rect.height - border).max(0);
            let vbar = if rows * 24 > (inner_h - 24).max(0) {
                metrics.scrollbar_size.max(0)
            } else {
                0
            };
            let usable = clean_rect.width - border - vbar;
            let widths: i32 = h.ui()[crafts]
                .columns()
                .iter()
                .map(|column| column.get_width())
                .sum();
            assert!(
                widths <= usable,
                "{width}: recipes fit without sideways scrolling: {widths} <= {usable}"
            );
            assert_eq!(h.ui()[crafts].horizontal_offset(), 0);
            // Every ingredient name of the Witch fits at 1024; any other cut
            // cell carries its full text in a one-line tooltip.
            let crafts_columns = w2_editor(&h, &doc)
                .grids
                .get(&FieldPath::new("crafts"))
                .expect("crafts grid")
                .columns
                .clone();
            let crafts_rows = h.ui()[crafts].rows();
            let mut saw_triple_digit_amount = false;
            for (col, column) in crafts_columns.iter().enumerate() {
                let width = h.ui()[crafts].columns()[col].get_width();
                let decoration = if column.reference { 8 + 20 + 17 } else { 8 };
                for row in 0..crafts_rows {
                    let text = h.ui()[crafts].cell(row, col);
                    if text.is_empty() {
                        continue;
                    }
                    let needed = h.ui().text_size(&text, false).width + decoration;
                    let cut = needed > width;
                    if column.label.starts_with("Ingredient ") {
                        assert!(
                            !cut,
                            "{width}: ingredient name {text:?} is cut in column {} ({width} px, needs {needed})",
                            column.label
                        );
                    }
                    if column.label == "×" {
                        assert!(
                            !cut,
                            "{width}: amount {text:?} is cut ({width} px, needs {needed})"
                        );
                        assert!(
                            width <= 40,
                            "{width}: amount columns stay as narrow as their widest value or header: {width} px"
                        );
                        saw_triple_digit_amount |= text.len() >= 3;
                    }
                    if cut {
                        let hint = h.ui()[crafts]
                            .cell_hint(row, col)
                            .unwrap_or_default()
                            .to_owned();
                        assert_eq!(
                            hint, text,
                            "{width}: a cut cell carries its full name in the tooltip"
                        );
                        assert!(!hint.contains('\n'), "cut cell tooltip is one line");
                    }
                }
            }
            assert!(
                saw_triple_digit_amount,
                "{width}: the Witch fixture includes 100/200 amounts"
            );
            button_offsets.push(check_buttons(&mut h, "crafts"));
            // Focusing the grid shows the list help paragraph in the help strip.
            h.ui()[crafts].select(None);
            h.focus_widget(crafts);
            let _ = h.render();
            let (_title, body) = w2_editor(&h, &doc).help_text();
            assert!(
                body.contains("Recipes the shop offers"),
                "{width}: focused crafts grid help strip: {body:?}"
            );
            save_app_screenshot(&mut h, &format!("r3-shop-witch-{width}-crafts.png"));
        } else {
            assert!(
                section_tabs.is_none_or(|tabs| h.widget_rect(tabs).is_none()),
                "{width}: wide windows show no section tabs"
            );
            let trades_rect = h.widget_rect(trades).expect("trades grid visible");
            let crafts_rect = h.widget_rect(crafts).expect("crafts grid visible");
            assert_eq!(trades_rect.y, crafts_rect.y, "{width}: side by side");
            assert!(
                trades_rect.right() <= crafts_rect.x,
                "{width}: lists do not overlap: {trades_rect:?} / {crafts_rect:?}"
            );
            assert!(
                crafts_rect.width > trades_rect.width,
                "{width}: split follows need: {trades_rect:?} / {crafts_rect:?}"
            );
            assert!(
                trades_rect.width > 200
                    && crafts_rect.width > 200
                    && trades_rect.width + crafts_rect.width <= scroll_rect.width,
                "{width}: both lists fit the editor width"
            );
            assert!(visible_rows(&mut h, trades) >= 8);
            assert!(visible_rows(&mut h, crafts) >= 8);
            button_offsets.push(check_buttons(&mut h, "trades"));
            button_offsets.push(check_buttons(&mut h, "crafts"));
            h.ui()[crafts].select(None);
            h.focus_widget(crafts);
            let _ = h.render();
            let (_title, body) = w2_editor(&h, &doc).help_text();
            assert!(
                body.contains("Recipes the shop offers"),
                "{width}: focused crafts grid help strip: {body:?}"
            );
            save_app_screenshot(&mut h, &format!("r3-shop-witch-{width}.png"));
        }
    }
    assert!(
        button_offsets.windows(2).all(|pair| pair[0].1 == pair[1].1),
        "buttons sit in the same place relative to the grid at every size: {button_offsets:?}"
    );
}

#[test]
fn r3_shop_other_editors_and_empty_state_screenshots() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r3-shop-others", 1366, 768)
    else {
        eprintln!("skipping r3_shop_other_editors: test data is missing");
        return;
    };
    // A shop without crafts: the empty Craft tab explains what to do.
    let shop_key = project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops.iter().find_map(|(key, record)| {
                let trades = matches!(record.get("trades"), Some(Value::List(rows)) if !rows.is_empty());
                let crafts_empty =
                    matches!(record.get("crafts"), Some(Value::List(rows)) if rows.is_empty())
                        || record.get("crafts").is_none();
                (trades && crafts_empty).then_some(key.clone())
            })
        })
        .expect("a shop without crafts");
    let doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: doc.clone(),
        tab: 0,
        section: 1,
    }));
    let _ = h.render();
    let editor = w2_editor(&h, &doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "empty crafts layout: {violations:#?}"
    );
    let crafts = editor
        .grids
        .get(&FieldPath::new("crafts"))
        .expect("crafts grid")
        .grid;
    assert_eq!(h.ui()[crafts].rows(), 0);
    let empty_label = editor.tab_layouts[0].sections[1]
        .items
        .iter()
        .find_map(|item| match item {
            crate::editor::record::TabItem::List(cell) => cell.empty_label,
            _ => None,
        })
        .expect("empty state label");
    assert!(
        h.widget_rect(empty_label).is_some(),
        "empty state is visible"
    );
    let caption = h.ui()[empty_label].caption().to_owned();
    assert!(
        caption.contains("Recipes the shop offers") && caption.contains("Add"),
        "empty state gives help and what to do: {caption:?}"
    );
    save_app_screenshot(&mut h, "r3-shop-no-crafts-1366.png");

    // Inn: questions remain a normal editable grid; layout fits.
    let inn_key = u1_find_inn_with_map(&project).expect("an inn with a map");
    let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &inn_doc);
    let _ = h.render();
    let editor = w2_editor(&h, &inn_doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(violations.is_empty(), "inn layout: {violations:#?}");
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(readability.is_empty(), "inn readability: {readability:#?}");
    let questions = editor
        .grids
        .get(&FieldPath::new("questions"))
        .expect("questions grid");
    assert_eq!(
        questions.columns.len(),
        2,
        "inn questions stay a two-column grid"
    );
    let question_widths: Vec<i32> = h.ui()[questions.grid]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .collect();
    assert!(
        question_widths[0] >= 150 && question_widths[1] >= 150,
        "inn Question and Answer columns share the spare width: {question_widths:?}"
    );
    assert!(
        (question_widths[0] - question_widths[1]).abs() <= 12,
        "similar free-text columns share spare width fairly: {question_widths:?}"
    );
    save_app_screenshot(&mut h, "r3-inn-1366.png");

    // Skill master: fixed spell requirements stay the requirements dialog,
    // while the skills grid keeps its columns.
    let (master_key, _) = u1_find_skill_master(&project).expect("a skill master");
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let editor = w2_editor(&h, &master_doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "skill master layout: {violations:#?}"
    );
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(
        readability.is_empty(),
        "skill master readability: {readability:#?}"
    );
    let skills = editor
        .grids
        .get(&FieldPath::new("skills"))
        .expect("skills grid");
    assert_eq!(
        skills.columns.len(),
        6,
        "skill master columns are unchanged"
    );
    assert!(
        skills
            .columns
            .iter()
            .any(|column| column.label == "Required spells"),
        "fixed spell requirements stay in their summary column"
    );
    let detail_lists = editor
        .master_details
        .get(&FieldPath::new("skills"))
        .map(|detail| detail.detail_lists.len())
        .unwrap_or(0);
    assert_eq!(
        detail_lists, 1,
        "required spells keep their slot dialog button"
    );
    // An empty class reference shows no class icon; a real class does.
    let skills_grid = skills.grid;
    let class_col = skills
        .columns
        .iter()
        .position(|column| column.label == "Class")
        .expect("Class column");
    let row = (0..h.ui()[skills_grid].rows())
        .find(|row| h.ui()[skills_grid].cell(*row, class_col) == "(none)")
        .expect("a skill with no class");
    assert!(
        h.ui()[skills_grid].cell_image(row, class_col).is_none(),
        "empty class reference has no icon"
    );
    let some_row = (0..h.ui()[skills_grid].rows())
        .find(|row| h.ui()[skills_grid].cell(*row, class_col) != "(none)")
        .expect("a class reference row");
    assert!(
        h.ui()[skills_grid]
            .cell_image(some_row, class_col)
            .is_some(),
        "a real class reference keeps its icon"
    );
    save_app_screenshot(&mut h, "r3-skill-master-1366.png");
}

#[test]
fn r3_shop_slot_cells_pick_clear_paste_undo_and_keyboard() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r3-shop-slots", 1920, 1080)
    else {
        eprintln!("skipping r3_shop_slot_cells_pick_clear_paste_undo_and_keyboard: missing data");
        return;
    };
    let key = Key::new("witch").expect("witch");
    let doc = m47_v1_open_record(&mut h, "shops", &key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (grid, columns, target) = {
        let editor = w2_editor(&h, &doc);
        let binding = editor.grids.get(&FieldPath::new("crafts")).expect("crafts");
        (binding.grid, binding.columns.clone(), editor.target.clone())
    };
    assert_eq!(h.ui()[grid].rows(), 12);
    assert_eq!(h.ui()[grid].cols(), 9);
    let labels: Vec<String> = columns.iter().map(|c| c.label.clone()).collect();
    assert_eq!(labels[0], "Crafted item");
    assert_eq!(labels[1], "Ingredient 1");
    assert_eq!(labels[2], "×");
    assert_eq!(labels[7], "Ingredient 4");
    assert_eq!(labels[8], "×");
    assert_eq!(h.ui()[grid].cell(0, 7), "", "empty slot item is quiet");
    assert_eq!(h.ui()[grid].cell(0, 8), "", "empty slot amount is quiet");
    assert_eq!(h.ui()[grid].cell(0, 1), "Penguin Meat");
    assert_eq!(h.ui()[grid].cell(0, 2), "3");
    assert_eq!(h.ui()[grid].cell(0, 3), "Blob Slime", "slot names show");
    // Ancient Plate recipes are told apart by the shared duplicate helper.
    let row10 = h.ui()[grid].cell(9, 0);
    let row11 = h.ui()[grid].cell(10, 0);
    assert_ne!(row10, row11);

    // Picking an item in an empty slot sets amount 1 in one undo step.
    h.ui()[grid].select(Some((0, 7)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "slot picker opens");
    h.type_text("royal potion");
    let _ = h.render();
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    let item_path = FieldPath::new("crafts[0].ingredients[3].item_id");
    let amount_path = FieldPath::new("crafts[0].ingredients[3].amount");
    assert_eq!(
        edit::value_at(&open.project, &target, &item_path).unwrap(),
        Value::Ref(RefValue::Key(Key::new("royal_potion").unwrap()))
    );
    assert_eq!(
        edit::value_at(&open.project, &target, &amount_path).unwrap(),
        Value::Int(1)
    );
    assert_eq!(h.ui()[grid].cell(0, 7), "Royal Potion");
    assert_eq!(h.ui()[grid].cell(0, 8), "1");
    let undo_cursor = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .unwrap()
            .undo
            .cursor()
    };
    let after_pick = undo_cursor(&h);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        edit::value_at(&open.project, &target, &item_path).unwrap(),
        Value::Ref(RefValue::None)
    );
    assert_eq!(
        edit::value_at(&open.project, &target, &amount_path).unwrap(),
        Value::Int(0)
    );
    assert_eq!(undo_cursor(&h), after_pick - 1, "one undo step");
    assert_eq!(h.ui()[grid].cell(0, 7), "");
    assert_eq!(h.ui()[grid].cell(0, 8), "");
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    assert_eq!(h.ui()[grid].cell(0, 8), "1");

    // Clearing the item clears the amount in one undo step.
    let before_clear = undo_cursor(&h);
    h.ui()[grid].select(Some((0, 7)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open());
    h.press_key(InputKey::Home, Modifiers::NONE);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        edit::value_at(&open.project, &target, &item_path).unwrap(),
        Value::Ref(RefValue::None)
    );
    assert_eq!(
        edit::value_at(&open.project, &target, &amount_path).unwrap(),
        Value::Int(0)
    );
    assert_eq!(
        undo_cursor(&h),
        before_clear + 1,
        "clearing item and amount is one undo step"
    );
    assert_eq!(h.ui()[grid].cell(0, 7), "");
    assert_eq!(h.ui()[grid].cell(0, 8), "");

    // Editing amount directly works too.
    h.ui()[grid].select(Some((0, 2)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("7");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    let open = h.app().open.as_ref().unwrap();
    assert_eq!(
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new("crafts[0].ingredients[0].amount")
        )
        .unwrap(),
        Value::Int(7)
    );
    assert_eq!(h.ui()[grid].cell(0, 2), "7");

    // An amount already above 0 is kept when an item is picked into the slot.
    h.send(Msg::Editor(EditorMsg::Cell {
        doc: doc.clone(),
        path: FieldPath::new("crafts"),
        row: 0,
        col: 8,
        text: "5".to_owned(),
    }));
    let _ = h.render();
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &amount_path
        )
        .unwrap(),
        Value::Int(5)
    );
    h.ui()[grid].select(Some((0, 7)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open());
    h.type_text("royal potion");
    let _ = h.render();
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &amount_path
        )
        .unwrap(),
        Value::Int(5),
        "picking an item into an empty slot keeps an existing positive amount"
    );

    // Pasting a whole recipe row in one paste and one undo step.
    h.set_clipboard("Whip\tSpider Leg\t2\tSnake Tooth\t3\tSnake Rattle\t4\tWingo Claw\t5");
    h.ui()[grid].select(Some((1, 0)));
    h.focus_widget(grid);
    let before_cursor = undo_cursor(&h);
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        for (index, (item, amount)) in [
            ("spider_leg", 2),
            ("snake_tooth", 3),
            ("snake_rattle", 4),
            ("wingo_claw", 5),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                edit::value_at(
                    &open.project,
                    &target,
                    &FieldPath::new(format!("crafts[1].ingredients[{index}].item_id")),
                )
                .unwrap(),
                Value::Ref(RefValue::Key(Key::new(item).unwrap()))
            );
            assert_eq!(
                edit::value_at(
                    &open.project,
                    &target,
                    &FieldPath::new(format!("crafts[1].ingredients[{index}].amount")),
                )
                .unwrap(),
                Value::Int(amount)
            );
        }
        assert_eq!(
            edit::value_at(&open.project, &target, &FieldPath::new("crafts[1].item_id")).unwrap(),
            Value::Ref(RefValue::Key(Key::new("whip").unwrap()))
        );
    }
    assert_eq!(undo_cursor(&h), before_cursor + 1, "paste is one undo step");
    assert_eq!(h.ui()[grid].cell(1, 1), "Spider Leg");
    assert_eq!(h.ui()[grid].cell(1, 2), "2");

    // Pasting just an item name in an empty slot sets amount 1 in one undo
    // step.
    h.set_clipboard("Dragon Claw");
    h.ui()[grid].select(Some((6, 7)));
    h.focus_widget(grid);
    let before_item_paste = undo_cursor(&h);
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(
                &open.project,
                &target,
                &FieldPath::new("crafts[6].ingredients[3].amount"),
            )
            .unwrap(),
            Value::Int(1)
        );
    }
    assert_eq!(h.ui()[grid].cell(6, 7), "Dragon Claw");
    assert_eq!(h.ui()[grid].cell(6, 8), "1");
    assert_eq!(
        undo_cursor(&h),
        before_item_paste + 1,
        "item paste with amount 1 is one undo step"
    );
}

#[test]
fn r3_shop_slot_cells_keyboard_f12_and_export_unchanged() {
    let Some((mut h, _temp, _hooks, _project)) =
        open_review_project("r3-shop-slot-keys", 1920, 1080)
    else {
        eprintln!("skipping r3_shop_slot_cells_keyboard_f12_and_export_unchanged: missing data");
        return;
    };
    let key = Key::new("witch").expect("witch");
    let doc = m47_v1_open_record(&mut h, "shops", &key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let export_shop = |h: &Harness<App>| -> Vec<u8> {
        let mut project = (*h.app().open.as_ref().expect("open").project).clone();
        let files = vanilla::export(&mut project).expect("vanilla export");
        files
            .into_iter()
            .find(|file| file.path == "pub/dts001.esf")
            .map(|file| file.bytes)
            .expect("vanilla shop pub file")
    };
    let before = export_shop(&h);
    let (grid, target) = {
        let editor = w2_editor(&h, &doc);
        (
            editor
                .grids
                .get(&FieldPath::new("crafts"))
                .expect("crafts grid")
                .grid,
            editor.target.clone(),
        )
    };
    let undo_cursor = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|d| d.key == doc)
            .expect("shop doc")
            .undo
            .cursor()
    };
    let cursor = undo_cursor(&h);
    h.focus_widget(grid);
    h.ui()[grid].select(Some((0, 0)));
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].caret(),
        Some((0, 1)),
        "Tab to ingredient 1 item"
    );
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].caret(),
        Some((0, 2)),
        "Tab to ingredient 1 amount"
    );
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("5");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &FieldPath::new("crafts[0].ingredients[0].amount"),
        )
        .unwrap(),
        Value::Int(5),
        "keyboard amount edit stores the value"
    );
    assert_ne!(export_shop(&h), before, "the edited slot exports");
    h.press_key(InputKey::Char('z'), command_modifiers());
    let _ = h.render();
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &FieldPath::new("crafts[0].ingredients[0].amount"),
        )
        .unwrap(),
        Value::Int(3),
        "undo restores the amount"
    );
    assert_eq!(
        export_shop(&h),
        before,
        "undo restores the export byte for byte"
    );
    assert_eq!(undo_cursor(&h), cursor);
    // F12 on a slot item reference follows the item.
    h.ui()[grid].select(Some((0, 3)));
    h.focus_widget(grid);
    h.press_key(InputKey::F(12), Modifiers::NONE);
    let _ = h.render();
    let blob = DocKey::Record {
        table: "items".to_owned(),
        key: Key::new("blob_slime").expect("blob slime"),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.open && document.key == blob),
        "F12 in an ingredient slot opens the ingredient item"
    );
    // The grid menu and duplicate/move act on whole recipe rows.
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    h.ui()[grid].select(Some((0, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::Char('d'), command_modifiers());
    let _ = h.render();
    assert_eq!(h.ui()[grid].rows(), 13, "duplicate adds a recipe row");
    h.press_key(InputKey::Char('z'), command_modifiers());
    let _ = h.render();
    assert_eq!(h.ui()[grid].rows(), 12, "undo removes the duplicated row");
    let first_item = |h: &Harness<App>| match edit::value_at(
        &h.app().open.as_ref().unwrap().project,
        &target,
        &FieldPath::new("crafts[0].item_id"),
    )
    .unwrap()
    {
        Value::Ref(RefValue::Key(key)) => key,
        other => panic!("first craft item: {other:?}"),
    };
    let original_first = first_item(&h);
    h.ui()[grid].select(Some((0, 0)));
    h.focus_widget(grid);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let _ = h.render();
    assert_ne!(
        first_item(&h),
        original_first,
        "Alt+Down moves the recipe row"
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    let _ = h.render();
    assert_eq!(first_item(&h), original_first);
    // Tab past the last cell adds a new recipe from the keyboard.
    let rows = h.ui()[grid].rows();
    let last_row = h.ui()[grid].rows() - 1;
    let last_col = h.ui()[grid].cols() - 1;
    h.ui()[grid].select(Some((last_row, last_col)));
    h.focus_widget(grid);
    h.press_key(InputKey::Tab, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].rows(),
        rows + 1,
        "Tab past the last recipe cell adds a row"
    );
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(
        h.ui()[pick].is_open(),
        "the new recipe opens its crafted item picker"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::GridEscape {
        doc: doc.clone(),
        path: FieldPath::new("crafts"),
        row: rows,
        col: 0,
    }));
    let _ = h.render();
    assert_eq!(
        h.ui()[grid].rows(),
        rows,
        "untouched keyboard row goes away"
    );
    assert_eq!(
        export_shop(&h),
        before,
        "leaving it unchanged keeps the export identical"
    );
}

#[test]
fn r3_shop_price_zero_text_reference_help_and_short_tooltips() {
    let Some((mut h, _temp, _hooks, _project)) =
        open_review_project("r3-shop-price-help", 1920, 1080)
    else {
        eprintln!("skipping r3_shop_price_zero: test data is missing");
        return;
    };
    let key = Key::new("witch").expect("witch");
    let doc = m47_v1_open_record(&mut h, "shops", &key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (trades, crafts, target) = {
        let editor = w2_editor(&h, &doc);
        (
            editor
                .grids
                .get(&FieldPath::new("trades"))
                .expect("trades grid")
                .clone(),
            editor
                .grids
                .get(&FieldPath::new("crafts"))
                .expect("crafts grid")
                .clone(),
            editor.target.clone(),
        )
    };
    let trade_labels: Vec<String> = trades.columns.iter().map(|c| c.label.clone()).collect();
    assert_eq!(
        trade_labels,
        vec!["Item", "Player buys", "Player sells", "Maximum amount"]
    );
    // Row 0 (Crow Claw) is not sold by the shop (buy price 0) but bought
    // (sell price 10); a hat row has sell price 0 ("Not bought").
    let trades_grid = trades.grid;
    assert_eq!(h.ui()[trades_grid].cell(0, 1), "Not sold");
    assert_eq!(h.ui()[trades_grid].cell(0, 2), "10");
    let row_not_bought = (0..h.ui()[trades_grid].rows())
        .find(|row| h.ui()[trades_grid].cell(*row, 2) == "Not bought")
        .expect("a trade the shop does not buy");
    assert!(h.ui()[trades_grid].cell(row_not_bought, 1) != "Not sold");
    // Typing a number over "Not sold" stores it and shows the number.
    h.ui()[trades_grid].select(Some((0, 1)));
    h.focus_widget(trades_grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.type_text("25");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(h.ui()[trades_grid].cell(0, 1), "25");
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &FieldPath::new("trades[0].buy_price"),
        )
        .unwrap(),
        Value::Int(25)
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    let _ = h.render();
    assert_eq!(h.ui()[trades_grid].cell(0, 1), "Not sold");

    // Reference help never shows an internal 64,008 range.
    let crafts_grid = crafts.grid;
    h.ui()[crafts_grid].select(Some((0, 1)));
    h.focus_widget(crafts_grid);
    let _ = h.render();
    let (title, body) = w2_editor(&h, &doc).help_text();
    assert_eq!(title, "Ingredient");
    assert!(
        body.contains("Item required by this ingredient slot")
            && !body.contains("64,008")
            && !body.contains("Range"),
        "ingredient reference help has no internal range: {body:?}"
    );
    // Scalar reference fields omit the range too.
    h.ui()[trades_grid].select(Some((0, 1)));
    h.focus_widget(trades_grid);
    let _ = h.render();
    let (buy_title, buy_body) = w2_editor(&h, &doc).help_text();
    assert_eq!(buy_title, "Player buys");
    assert!(
        buy_body.contains("Gold the player pays"),
        "buy price help is from the player's side: {buy_body:?}"
    );
    let class_ref = ref_field_binding(h.app(), &doc, &FieldPath::new("class_requirement"));
    assert!(
        !h.ui()[class_ref.link].hint_text().contains("Range")
            && !h.ui()[class_ref.link].hint_text().contains('\n'),
        "class reference tooltip is short and has no internal range: {:?}",
        h.ui()[class_ref.link].hint_text()
    );
    // Every field tooltip in the shop editor is one short line.
    let tooltip_editor = w2_editor(&h, &doc);
    for (path, binding) in &tooltip_editor.fields {
        let (hint, label) = match binding {
            FieldBinding::Str { widget } => (h.ui()[*widget].hint_text().to_owned(), None),
            FieldBinding::IntSpin { widget } => (h.ui()[*widget].hint_text().to_owned(), None),
            FieldBinding::Ref { field } => (
                h.ui()[field.link].hint_text().to_owned(),
                Some(h.ui()[field.link].hint_text().to_owned()),
            ),
            _ => continue,
        };
        assert!(
            !hint.contains('\n'),
            "field {path} tooltip is one line: {hint:?}"
        );
        assert!(
            hint.chars().count() <= 72,
            "field {path} tooltip is short: {hint:?}"
        );
        if let Some(label) = label {
            assert!(!label.contains('\n'));
        }
    }
    // Adding a row updates the counts in the section caption.
    h.send(Msg::Editor(EditorMsg::AddRow {
        doc: doc.clone(),
        path: FieldPath::new("crafts"),
    }));
    let _ = h.render();
    let captions: Vec<String> = w2_editor(&h, &doc)
        .tab_layouts
        .iter()
        .flat_map(|tab| tab.sections.iter().map(|s| s.caption.clone()))
        .collect();
    assert!(
        captions.contains(&"Crafts (13)".to_owned()),
        "row count follows edits: {captions:?}"
    );
}
