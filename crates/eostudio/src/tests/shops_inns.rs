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
            editor.tab_scroll("Crafts").unwrap_or(editor.scroll),
            crafts_grid,
            ingredients.grid,
            ingredients_label,
        )
    };
    select_doc_tab(&mut h, &doc, "Crafts");
    let scroll = doc_tab_scroll(&h, &doc, "Crafts");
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
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/f1-shop.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save shop editor snapshot");

    // Add a new craft row (outer grid Add) and check the nested grid follows
    // the newly selected row.
    h.send(Msg::Editor(EditorMsg::AddRow {
        doc: doc.clone(),
        path: crafts_path.clone(),
    }));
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
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the nested picker");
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
