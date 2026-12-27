use super::harness::*;

#[test]
fn nested_craft_ingredients_edit_add_pick_undo_save_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping nested_craft_ingredients_edit_add_pick_undo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping nested_craft_ingredients_edit_add_pick_undo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("nested-crafts");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let crafts_path = FieldPath::new("crafts");
    let first_ingredients_path = FieldPath::new("crafts[0].ingredients");
    let first_ingredient_path = FieldPath::new("crafts[0].ingredients[0].item_id");
    let (shop_key, shop_name, craft_name, existing_crafts) = initial_project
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
                let craft_name = match crafts.first() {
                    Some(Value::Struct(craft)) => match craft.get("item_id") {
                        Some(Value::Ref(RefValue::Key(item_key))) => initial_project
                            .tables
                            .get("items")
                            .and_then(|items| items.get(item_key))
                            .and_then(|item| item.get("name"))
                            .and_then(|value| match value {
                                Value::Str(name) => Some(name.clone()),
                                _ => None,
                            })
                            .unwrap_or_else(|| item_key.as_str().to_owned()),
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                Some((key.clone(), name, craft_name, crafts.len()))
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

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let (panel_id, _unused_scroll, crafts_grid, ingredients_grid, ingredients_label) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.open && document.key == doc)
            .expect("the shop document opens");
        let editor = document.editor.as_ref().expect("record editor");
        let crafts_grid = editor.grids.get(&crafts_path).expect("crafts grid").grid;
        let ingredients = editor
            .grids
            .get(&first_ingredients_path)
            .expect("nested ingredients grid for craft 0");
        let ingredients_label = ingredients
            .parent
            .as_ref()
            .expect("nested grid parent")
            .label;
        (
            doc.panel_id(),
            editor.scroll,
            crafts_grid,
            ingredients.grid,
            ingredients_label,
        )
    };
    let scroll = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("shop editor")
        .scroll;
    assert_eq!(h.ui()[ingredients_grid].cell(0, 0), old_ingredient_name);
    let label = h.ui()[ingredients_label].caption().to_owned();
    assert!(
        label.starts_with("Ingredients of "),
        "nested grid label: {label}"
    );
    assert!(
        label.contains(&craft_name),
        "nested grid label {label:?} names the crafted item {craft_name:?}"
    );

    // Scroll the crafts group and nested grid into view and snapshot the editor.
    let _ = h.render();
    if let (Some(scroll_rect), Some(ingredients_rect)) =
        (h.widget_rect(scroll), h.widget_rect(ingredients_grid))
    {
        let current = h.ui()[scroll].position().y;
        let target = (current + (ingredients_rect.y - scroll_rect.y) - 200).max(0);
        h.ui()[scroll].scroll_to(Point::new(0, target));
        let _ = h.render();
    }
    let snapshot = review_dir().join("f1-shop.png");
    h.render()
        .save_png(&snapshot)
        .expect("save shop editor snapshot");

    // Add a new craft row (outer grid Add) and check the nested grid follows
    // the newly selected row.
    h.send(Msg::Editor(EditorMsg::AddRow {
        doc: doc.clone(),
        path: crafts_path.clone(),
    }));
    // Adding a row focuses it and opens its first reference picker; dismiss
    // that picker before editing the nested ingredients grid.
    let outer_pick = h.app().ref_ui.picker.pick_list();
    if h.ui()[outer_pick].is_open() {
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }
    let new_craft_index = existing_crafts;
    let new_ingredients_path = FieldPath::new(format!("crafts[{new_craft_index}].ingredients"));
    let new_ingredient_cell_path =
        FieldPath::new(format!("crafts[{new_craft_index}].ingredients[0].item_id"));
    let (nested_grid, new_label) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("shop document");
        let editor = document.editor.as_ref().expect("record editor");
        let nested = editor
            .grids
            .get(&new_ingredients_path)
            .expect("nested grid followed the new outer row");
        let label = nested.parent.as_ref().expect("nested parent").label;
        (nested.grid, label)
    };
    assert_eq!(
        h.ui()[crafts_grid].caret(),
        Some((new_craft_index, 0)),
        "the new craft row is selected"
    );
    assert!(
        h.ui()[new_label].caption().starts_with("Ingredients of "),
        "new row label: {}",
        h.ui()[new_label].caption()
    );
    assert_eq!(h.ui()[nested_grid].cell(0, 0), "(empty slot)");

    // Change the new craft's first ingredient through the reference picker.
    h.ui()[nested_grid].select(Some((0, 0)));
    h.focus_widget(nested_grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "F2 opens the nested picker");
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
    assert_eq!(h.ui()[nested_grid].cell(0, 0), picker_target.name);

    // Undo and redo from the nested grid refresh its cell; undo again leaves
    // the added craft with an empty ingredient, then save.
    h.focus_widget(nested_grid);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::None)
        );
    }
    assert_eq!(h.ui()[nested_grid].cell(0, 0), "(empty slot)");
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &shop_ref, &new_ingredient_cell_path).unwrap(),
            Value::Ref(RefValue::Key(picker_target.key.clone()))
        );
    }
    assert_eq!(h.ui()[nested_grid].cell(0, 0), picker_target.name);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    assert_eq!(h.ui()[nested_grid].cell(0, 0), "(empty slot)");
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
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
    let _ = shop_name;
}

#[test]
fn fb4_shop_editor_is_one_panel_with_trades_and_crafts_sized_at_both_resolutions() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb4 shop panel: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb4 shop panel: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb4-shop-panel");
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
        "shop editor has no tabs: {:?}",
        editor.tab_captions()
    );
    let section_captions: Vec<String> = editor.tab_layouts[0]
        .sections
        .iter()
        .map(|section| section.caption.clone())
        .collect();
    assert_eq!(section_captions, vec!["Trades", "Crafts"]);

    let check = |h: &mut Harness<App>, doc: &DocKey, label: &str| {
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
        let (trades, crafts, nested) = {
            let editor = w2_editor(h, doc);
            let trades = editor
                .grids
                .get(&FieldPath::new("trades"))
                .expect("trades grid")
                .grid;
            let crafts = editor
                .grids
                .get(&FieldPath::new("crafts"))
                .expect("crafts grid")
                .grid;
            let nested = editor
                .grids
                .get(&FieldPath::new("crafts[0].ingredients"))
                .expect("nested ingredients grid")
                .grid;
            (trades, crafts, nested)
        };
        let scroll_rect = h.widget_rect(scroll).expect("shop scroll visible");
        let trades_rect = h.widget_rect(trades).expect("trades grid visible");
        let crafts_rect = h.widget_rect(crafts).expect("crafts grid visible");
        let nested_rect = h.widget_rect(nested).expect("ingredients grid visible");
        // The 2 px dock frame trims 4 px from the document client height (2026 border
        // work); 96 px keeps both grids showing several rows at 1024x768.
        assert!(
            trades_rect.height >= 96,
            "{label}: trades grid is usable: {trades_rect:?}"
        );
        assert!(
            crafts_rect.height >= 96,
            "{label}: crafts grid is usable: {crafts_rect:?}"
        );
        assert!(
            nested_rect.height >= 56,
            "{label}: ingredients grid is usable: {nested_rect:?}"
        );
        for (name, rect) in [
            ("trades", trades_rect),
            ("crafts", crafts_rect),
            ("ingredients", nested_rect),
        ] {
            assert!(
                rect.x >= scroll_rect.x
                    && rect.right() <= scroll_rect.right()
                    && rect.y >= scroll_rect.y
                    && rect.bottom() <= scroll_rect.bottom(),
                "{label}: {name} grid {rect:?} inside visible scroll {scroll_rect:?}"
            );
        }
        assert!(
            trades_rect.right() <= crafts_rect.x
                || crafts_rect.right() <= trades_rect.x
                || trades_rect.bottom() <= crafts_rect.y
                || crafts_rect.bottom() <= trades_rect.y,
            "{label}: trades {trades_rect:?} and crafts {crafts_rect:?} do not overlap"
        );
        for field in ["name", "min_level", "max_level", "class_requirement"] {
            assert!(
                editor.fields.contains_key(&FieldPath::new(field)),
                "{label}: header field {field} stays in the Record panel"
            );
        }
        (trades_rect, crafts_rect)
    };

    let (trades_1024, crafts_1024) = check(&mut h, &doc, "1024x768");
    assert!(
        trades_1024.bottom() <= crafts_1024.y || crafts_1024.bottom() <= trades_1024.y,
        "at 1024x768 the shop lists stack vertically: {trades_1024:?} / {crafts_1024:?}"
    );
    save_app_screenshot(&mut h, "fb4-shell-shop-1024.png");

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
    let (trades_1920, crafts_1920) = check(&mut wide, &wide_doc, "1920x1080");
    assert!(
        trades_1920.right() <= crafts_1920.x || crafts_1920.right() <= trades_1920.x,
        "at 1920x1080 the shop lists sit side by side: {trades_1920:?} / {crafts_1920:?}"
    );
    save_app_screenshot(&mut wide, "fb4-shell-shop-1920.png");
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
        for path in ["trades", "crafts", "crafts[0].ingredients"] {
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
        }
        save_app_screenshot(&mut h, &format!("w1-layout-{size}-shop.png"));
    }
}
