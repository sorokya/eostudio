//! r2-records: finish a record without leaving it.

use super::harness::*;

use crate::dialogs::bulk_edit::{BulkEditDialog, BulkWidget};
use crate::display;
use crate::msg::{BulkMsg, BulkNumberOp};
use bevel::{ListView, PickList};
use eostudio_core::record::Value;

fn open_r2_project(
    label: &str,
    width: i32,
    height: i32,
) -> Option<(Harness<App>, TempDir, TestHooks)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
    };
    h.paint();
    h.paint();
    Some((h, temp, hooks))
}

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn enum_row(project: &Project, table: &str, enum_name: &str, variant: &str) -> usize {
    let schema = project.schema(table).expect("schema");
    let values: Vec<String> = schema
        .enum_def(enum_name)
        .expect("enum")
        .values
        .keys()
        .cloned()
        .collect();
    values
        .iter()
        .position(|candidate| candidate == variant)
        .unwrap_or_else(|| panic!("{enum_name} has {variant}"))
}

fn has_attached_records(project: &Project, table: &str, key: &Key) -> bool {
    project
        .attached
        .get(table)
        .and_then(|owners| owners.get(key))
        .is_some_and(|records| !records.is_empty())
}

fn first_npc_key(project: &Project) -> Key {
    project
        .tables
        .get("npcs")
        .and_then(|records| records.keys().next())
        .expect("an NPC")
        .clone()
}

fn preview_rows(
    h: &mut Harness<App>,
    preview: Handle<ListView<Msg>>,
) -> Vec<(String, String, String, String)> {
    let len = h.ui()[preview].len();
    (0..len)
        .map(|row| {
            let item = h.ui()[preview].item(row);
            (
                item.text(0).to_owned(),
                item.text(1).to_owned(),
                item.text(2).to_owned(),
                item.text(3).to_owned(),
            )
        })
        .collect()
}

#[test]
fn r2_review_shop_item_column_caps_duplicate_detail_width() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-review-shop-item-width", 1024, 768)
    else {
        eprintln!(
            "skipping r2_review_shop_item_column_caps_duplicate_detail_width: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let item_keys: Vec<Key> = project
        .tables
        .get("items")
        .expect("items")
        .keys()
        .cloned()
        .collect();
    let labels: std::collections::HashMap<Key, String> =
        display::record_choice_labels(&project, "items", &item_keys)
            .into_iter()
            .collect();
    let Some((item_key, label)) = labels
        .iter()
        .filter(|(_, label)| label.contains(" \u{2014} "))
        .max_by_key(|(_, label)| label.chars().count())
        .map(|(key, label)| (key.clone(), label.clone()))
    else {
        eprintln!(
            "skipping r2_review_shop_item_column_caps_duplicate_detail_width: no duplicate item name"
        );
        return;
    };
    let mut row_index = None;
    let shop_key = project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops.iter().find_map(|(shop_key, shop)| {
                let Value::List(trades) = shop.get("trades")? else {
                    return None;
                };
                trades.iter().enumerate().find_map(|(index, trade)| {
                    let Value::Struct(trade) = trade else {
                        return None;
                    };
                    (trade.get("item_id") == Some(&Value::Ref(RefValue::Key(item_key.clone()))))
                        .then(|| {
                            row_index = Some(index);
                            shop_key.clone()
                        })
                })
            })
        })
        .expect("a shop row using the long duplicate item label");
    let row = row_index.expect("trade row index");
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let trades_grid = w2_editor(&h, &doc)
        .grids
        .get(&FieldPath::new("trades"))
        .expect("trades grid")
        .grid;
    let width = h.ui()[trades_grid].columns()[0].width();
    assert!(
        width <= 230,
        "the item column does not grow past about 220 px for a long duplicate detail: {width} px for {label:?}"
    );
    assert_eq!(h.ui()[trades_grid].cell(row, 0), label);
    let needed = h.ui().text_size(&label, false).width + 8 + 20 + 17;
    assert!(
        needed > width,
        "the long label is cut: needs {needed} in {width}"
    );
    let hint = h.ui()[trades_grid]
        .cell_hint(row, 0)
        .unwrap_or_default()
        .to_owned();
    assert_eq!(
        hint, label,
        "a cut item cell shows the whole text in its one-line tooltip"
    );
    assert!(!hint.contains('\n'), "the cell tooltip is one line");
}

#[test]
fn r2_records_picker_create_assigns_and_undoes_in_one_step() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-create", 1024, 768) else {
        eprintln!(
            "skipping r2_records_picker_create_assigns_and_undoes_in_one_step: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let npc_key = first_npc_key(&project);
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let target = RecordRef::new("npcs", npc_key);
    let shop_row = enum_row(&project, "npcs", "NpcType", "Shop");
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: FieldPath::new("type"),
        row: shop_row,
    }));
    settle(&mut h);

    let field = ref_field_binding(h.app(), &doc, &FieldPath::new("behavior_id"));
    let before_value = edit::value_at(
        &h.app().open.as_ref().unwrap().project,
        &target,
        &FieldPath::new("behavior_id"),
    )
    .unwrap();
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the shop picker");
    h.type_text("Test Bazaar");
    settle(&mut h);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);

    let (shop_key, shop_record) = {
        let open = h.app().open.as_ref().unwrap();
        let shops = open.project.tables.get("shops").unwrap();
        let found = shops
            .iter()
            .find(|(_, record)| {
                matches!(record.get("name"), Some(Value::Str(name)) if name == "Test Bazaar")
            })
            .expect("the typed name creates a shop");
        (found.0.clone(), found.1.clone())
    };
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &FieldPath::new("behavior_id")
        )
        .unwrap(),
        Value::Ref(RefValue::Key(shop_key.clone()))
    );
    assert!(
        h.has_focus(field.focus),
        "picking a created record returns focus to the same reference field"
    );
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(true));

    // One Ctrl+Z removes both the assignment and the created shop.
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &FieldPath::new("behavior_id")).unwrap(),
            before_value
        );
        assert!(
            !open
                .project
                .tables
                .get("shops")
                .unwrap()
                .contains_key(&shop_key),
            "undo removes the shop created by the picker"
        );
    }
    press_redo(&mut h);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &FieldPath::new("behavior_id")).unwrap(),
            Value::Ref(RefValue::Key(shop_key.clone()))
        );
        assert_eq!(
            open.project.tables.get("shops").unwrap().get(&shop_key),
            Some(&shop_record),
            "redo restores the created shop"
        );
    }
}

#[test]
fn r2_review_int_id_create_reserves_numbers_for_both_fields() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-review-int-id", 1024, 768) else {
        eprintln!(
            "skipping r2_review_int_id_create_reserves_numbers_for_both_fields: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let item_keys: Vec<Key> = project
        .tables
        .get("items")
        .expect("items")
        .keys()
        .take(2)
        .cloned()
        .collect();
    assert_eq!(item_keys.len(), 2, "two items to edit");
    let teleport_row = enum_row(&project, "items", "ItemType", "Teleport");
    let before_maps_high_water = project
        .lock
        .table("maps")
        .map(|lock| lock.high_water())
        .unwrap_or(0);

    let pick_new_map = |h: &mut Harness<App>, item_key: &Key, name: &str| -> Key {
        let maps_before: std::collections::BTreeSet<Key> = h
            .app()
            .open
            .as_ref()
            .unwrap()
            .project
            .map_documents
            .keys()
            .cloned()
            .collect();
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: item_key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(h);
        h.send(Msg::Editor(EditorMsg::Enum {
            doc: doc.clone(),
            path: FieldPath::new("type"),
            row: teleport_row,
        }));
        settle(h);
        let field = ref_field_binding(h.app(), &doc, &FieldPath::new("spec1"));
        h.focus_widget(field.focus);
        h.press_key(InputKey::Down, Modifiers::ALT);
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(
            h.ui()[pick].is_open(),
            "Teleport spec1 opens the map picker"
        );
        h.type_text(name);
        settle(h);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        settle(h);
        let maps = &h.app().open.as_ref().unwrap().project.map_documents;
        maps.keys()
            .find(|key| !maps_before.contains(*key))
            .cloned()
            .expect("a newly created map")
    };

    // Create the later key first, then the earlier key, so a build assigns them
    // in the opposite order of creation.
    let zeta_key = pick_new_map(&mut h, &item_keys[0], "Zzzz Review Map");
    let zeta_id = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .lock
        .table("maps")
        .and_then(|lock| lock.id_of(&zeta_key))
        .expect("the created map's number is reserved when it is created");
    // Undo/redo keeps the reservation with the created map in the same step.
    h.focus_widget(
        ref_field_binding(
            h.app(),
            &DocKey::Record {
                table: "items".to_owned(),
                key: item_keys[0].clone(),
            },
            &FieldPath::new("spec1"),
        )
        .focus,
    );
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(!open.project.map_documents.contains_key(&zeta_key));
        assert!(
            open.project
                .lock
                .table("maps")
                .and_then(|lock| lock.key_of(zeta_id))
                .is_none(),
            "undo removes the reserved number with the created map"
        );
    }
    press_redo(&mut h);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(open.project.map_documents.contains_key(&zeta_key));
        assert_eq!(
            open.project
                .lock
                .table("maps")
                .and_then(|lock| lock.id_of(&zeta_key)),
            Some(zeta_id),
            "redo restores the reserved number"
        );
    }

    let alpha_key = pick_new_map(&mut h, &item_keys[1], "Aaaa Review Map");
    assert!(
        alpha_key.as_str() < zeta_key.as_str(),
        "the second created map sorts before the first: {alpha_key} vs {zeta_key}"
    );
    assert!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .lock
            .table("maps")
            .map(|lock| lock.high_water())
            .unwrap_or(0)
            >= before_maps_high_water + 2,
        "two numbers were reserved for the two created maps"
    );

    // Build the project and check both fields point at their own created map.
    let mut built = (*h.app().open.as_ref().unwrap().project).clone();
    let target =
        eostudio_core::project::Target::default_for(eostudio_core::project::TargetFormat::Vanilla);
    let fs = eostudio_core::project::MemoryFs::new();
    let mut options = eostudio_formats::build::BuildOptions::new(&fs, "project");
    options.allow_errors = true;
    eostudio_formats::build::run_export(&mut built, &target, &options).expect("build");
    let maps_lock = built.lock.table("maps").expect("maps lock after build");
    for (item_key, map_key) in [(&item_keys[0], &zeta_key), (&item_keys[1], &alpha_key)] {
        let value = edit::value_at(
            &built,
            &RecordRef::new("items", item_key.clone()),
            &FieldPath::new("spec1"),
        )
        .expect("spec1 value");
        let Value::Int(number) = value else {
            panic!("Teleport map spec1 is a number: {value:?}");
        };
        let id = u32::try_from(number).expect("positive map id");
        assert_eq!(
            maps_lock.key_of(id),
            Some(map_key),
            "item {item_key} points at its own created map after build"
        );
    }
}

#[test]
fn r2_records_picker_rows_show_schema_details_not_keys_and_quest_titles() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-details", 1024, 768) else {
        eprintln!(
            "skipping r2_records_picker_rows_show_schema_details_not_keys_and_quest_titles: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let npc_key = first_npc_key(&project);
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let quest_row = enum_row(&project, "npcs", "NpcType", "Quest");
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: FieldPath::new("type"),
        row: quest_row,
    }));
    settle(&mut h);
    let field = ref_field_binding(h.app(), &doc, &FieldPath::new("behavior_id"));
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let task_pick: Handle<PickList<Msg>> = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[task_pick].is_open());
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("quest picker entries")
        .to_vec();
    for entry in entries.iter().skip(1) {
        let key = entry.key.as_ref().expect("quest key");
        let title = display::quest_name(&project, key);
        assert_eq!(
            entry.label, title,
            "quest picker rows show the quest title, not the key"
        );
        assert_ne!(entry.label, key.as_str());
    }
    h.send(Msg::Ref(RefMsg::Cancelled));
    settle(&mut h);

    // An item picker row carries schema details (type, level or price), never a raw key.
    let shop_row = enum_row(&project, "npcs", "NpcType", "Shop");
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: FieldPath::new("type"),
        row: shop_row,
    }));
    settle(&mut h);
    let shop_field = ref_field_binding(h.app(), &doc, &FieldPath::new("behavior_id"));
    h.focus_widget(shop_field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[task_pick].is_open());
    let shop_entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("shop picker entries")
        .to_vec();
    for entry in shop_entries.iter().skip(1) {
        let key = entry.key.as_ref().expect("shop key");
        if let Some(detail) = entry.detail.as_deref() {
            assert_ne!(detail, key.as_str(), "picker detail is not the raw key");
        }
    }
    h.send(Msg::Ref(RefMsg::Cancelled));
    settle(&mut h);
}

#[test]
fn r2_records_grid_picker_create_returns_to_the_same_cell_in_one_undo_step() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-grid-create", 1024, 768) else {
        eprintln!(
            "skipping r2_records_grid_picker_create_returns_to_the_same_cell_in_one_undo_step: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let npc_key = npc_with_drops(&project).expect("an NPC with drops");
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let target = RecordRef::new("npcs", npc_key);
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    select_doc_tab(&mut h, &doc, "Drops");
    let drops_grid = w2_editor(&h, &doc)
        .grids
        .get(&FieldPath::new("drops[0].drops"))
        .expect("drops grid")
        .grid;
    let cell_path = FieldPath::new("drops[0].drops[0].item_id");
    let old_value =
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &cell_path).unwrap();
    h.ui()[drops_grid].set_selected(Some((0, 0)));
    h.focus_widget(drops_grid);
    h.press_key(InputKey::F(2), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "F2 opens the item picker");
    h.type_text("R2 Test Item");
    settle(&mut h);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    let (item_key, item_record) = {
        let open = h.app().open.as_ref().unwrap();
        let items = open.project.tables.get("items").unwrap();
        let found = items
            .iter()
            .find(|(_, record)| {
                matches!(record.get("name"), Some(Value::Str(name)) if name == "R2 Test Item")
            })
            .expect("the typed name creates an item");
        (found.0.clone(), found.1.clone())
    };
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &cell_path).unwrap(),
        Value::Ref(RefValue::Key(item_key.clone()))
    );
    assert!(
        h.has_focus(drops_grid),
        "picking returns focus to the same cell"
    );
    assert_eq!(h.ui()[drops_grid].cell(0, 0), "R2 Test Item");

    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &cell_path).unwrap(),
            old_value
        );
        assert!(
            !open
                .project
                .tables
                .get("items")
                .unwrap()
                .contains_key(&item_key)
        );
    }
    press_redo(&mut h);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &cell_path).unwrap(),
            Value::Ref(RefValue::Key(item_key.clone()))
        );
        assert_eq!(
            open.project.tables.get("items").unwrap().get(&item_key),
            Some(&item_record)
        );
    }
}

#[test]
fn r2_records_attached_tabs_always_show_and_first_edit_creates_record() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping r2_records_attached_tabs_always_show_and_first_edit_creates_record: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping r2_records_attached_tabs_always_show_and_first_edit_creates_record: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("r2-records-attached");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = first_npc_key(&project);
    for table in ["drops", "talk"] {
        if project.schema(table).is_some() {
            project.set_attached(table, &npc_key, Vec::new());
        }
    }
    let root = project_dir.to_string_lossy().into_owned();
    project
        .save(&NativeFs, &root)
        .expect("save without attachments");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let target = RecordRef::new("npcs", npc_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let editor = w2_editor(&h, &doc);
    let tabs = editor.tab_captions();
    assert!(
        tabs.iter().any(|tab| tab.starts_with("Drops (")),
        "Drops tab always shows: {tabs:?}"
    );
    assert!(
        tabs.iter().any(|tab| tab == "Talk"),
        "Talk tab always shows: {tabs:?}"
    );
    let dock = h.app().dock;
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());

    select_doc_tab(&mut h, &doc, "Drops");
    settle(&mut h);
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .attached
            .get("drops")
            .is_some_and(|owners| owners
                .get(&npc_key)
                .is_some_and(|records| !records.is_empty())),
        "opening the Drops tab must not create the attached record"
    );
    select_doc_tab(&mut h, &doc, "Talk");
    settle(&mut h);
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));

    // First edit in Talk: changing the rate creates the talk record in the same undo step.
    let rate_path = FieldPath::new("talk[0].rate");
    let rate_spin = match w2_editor(&h, &doc).fields.get(&rate_path) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("talk rate spin: {other:?}"),
    };
    h.focus_widget(rate_spin);
    h.press_key(InputKey::Up, Modifiers::NONE);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &target, &rate_path).unwrap(),
            Value::Int(1)
        );
        assert!(
            has_attached_records(&open.project, "talk", &npc_key),
            "first edit creates the talk attached record"
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(true));
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(
            !has_attached_records(&open.project, "talk", &npc_key),
            "undo removes the attached record created on the first edit"
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));

    // First edit in Drops: inserting a row creates the drops record in one step.
    select_doc_tab(&mut h, &doc, "Drops");
    settle(&mut h);
    let drops_path = FieldPath::new("drops[0].drops");
    h.send(Msg::Editor(EditorMsg::InsertRow {
        doc: doc.clone(),
        path: drops_path.clone(),
    }));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let rows = match edit::value_at(&open.project, &target, &drops_path).unwrap() {
            Value::List(rows) => rows,
            other => panic!("drops list: {other:?}"),
        };
        assert_eq!(rows.len(), 1);
        assert!(has_attached_records(&open.project, "drops", &npc_key));
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(true));
    h.focus_widget(w2_editor(&h, &doc).grids.get(&drops_path).unwrap().grid);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert!(
            !has_attached_records(&open.project, "drops", &npc_key),
            "undo removes the attached drops record created on the first edit"
        );
    }
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
}

#[test]
fn r2_records_attach_to_npc_sets_type_and_link_and_asks_before_replacing() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-attach", 1024, 768) else {
        eprintln!(
            "skipping r2_records_attach_to_npc_sets_type_and_link_and_asks_before_replacing: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let shop_key = project
        .tables
        .get("shops")
        .and_then(|records| records.keys().next())
        .expect("a shop")
        .clone();
    let target_table_shop = RecordRef::new("shops", shop_key.clone());
    let npcs = project.tables.get("npcs").expect("npcs");
    let is_empty_ref = |value: Option<&Value>| {
        matches!(
            value,
            None | Some(Value::Ref(RefValue::None)) | Some(Value::Int(0))
        )
    };
    let free_key = npcs
        .iter()
        .find(|(_, record)| is_empty_ref(record.get("behavior_id")))
        .map(|(key, _)| key.clone())
        .expect("an NPC with no link");
    let linked_key = npcs
        .iter()
        .find(|(key, record)| {
            *key != &free_key
                && matches!(
                    record.get("behavior_id"),
                    Some(Value::Ref(RefValue::Key(_)))
                )
                && record.get("behavior_id") != Some(&Value::Ref(RefValue::Key(shop_key.clone())))
        })
        .map(|(key, _)| key.clone())
        .expect("an NPC linked to another record");
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    settle(&mut h);
    let button = w2_editor(&h, &shop_doc)
        .references
        .attach_button
        .expect("Attach to NPC button on the shop");
    assert_eq!(h.ui()[button].caption(), "Attach to NPC\u{2026}");
    h.click_widget(button);
    settle(&mut h);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Attach opens the NPC picker");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("attach picker entries")
        .to_vec();
    let free_row = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&free_key))
        .expect("free NPC listed");
    h.send(Msg::Ref(RefMsg::Picked(free_row)));
    settle(&mut h);
    let source = RecordRef::new("npcs", free_key.clone());
    let old_type = edit::value_at(&project, &source, &FieldPath::new("type")).unwrap();
    let old_link = edit::value_at(&project, &source, &FieldPath::new("behavior_id")).unwrap();
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &source, &FieldPath::new("type")).unwrap(),
            Value::Enum("Shop".to_owned())
        );
        assert_eq!(
            edit::value_at(&open.project, &source, &FieldPath::new("behavior_id")).unwrap(),
            Value::Ref(RefValue::Key(shop_key.clone()))
        );
    }
    // Undo/redo in the shop tab undo both fields together.
    h.focus_widget(button);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &source, &FieldPath::new("type")).unwrap(),
            old_type
        );
        assert_eq!(
            edit::value_at(&open.project, &source, &FieldPath::new("behavior_id")).unwrap(),
            old_link
        );
    }
    press_redo(&mut h);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &source, &FieldPath::new("type")).unwrap(),
            Value::Enum("Shop".to_owned())
        );
    }

    // Choosing an NPC that already has a link asks before replacing it.
    let source_linked = RecordRef::new("npcs", linked_key.clone());
    let linked_old_type =
        edit::value_at(&project, &source_linked, &FieldPath::new("type")).unwrap();
    let linked_old_link =
        edit::value_at(&project, &source_linked, &FieldPath::new("behavior_id")).unwrap();
    h.click_widget(button);
    settle(&mut h);
    let linked_row = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&linked_key))
        .expect("linked NPC listed");
    h.send(Msg::Ref(RefMsg::Picked(linked_row)));
    settle(&mut h);
    assert!(
        h.app().pending_attach.is_some(),
        "replacing an existing link asks first"
    );
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &source_linked,
            &FieldPath::new("behavior_id")
        )
        .unwrap(),
        linked_old_link,
        "nothing changes before the answer"
    );
    h.send(Msg::Ref(RefMsg::AttachConfirmResult(
        bevel::ModalResult::No,
    )));
    settle(&mut h);
    assert!(h.app().pending_attach.is_none());
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &source_linked,
            &FieldPath::new("behavior_id")
        )
        .unwrap(),
        linked_old_link
    );
    // Yes replaces the link in one undo step.
    h.click_widget(button);
    settle(&mut h);
    h.send(Msg::Ref(RefMsg::Picked(linked_row)));
    settle(&mut h);
    h.send(Msg::Ref(RefMsg::AttachConfirmResult(
        bevel::ModalResult::Yes,
    )));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &source_linked, &FieldPath::new("type")).unwrap(),
            Value::Enum("Shop".to_owned())
        );
        assert_eq!(
            edit::value_at(
                &open.project,
                &source_linked,
                &FieldPath::new("behavior_id")
            )
            .unwrap(),
            Value::Ref(RefValue::Key(shop_key.clone()))
        );
    }
    h.focus_widget(button);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            edit::value_at(&open.project, &source_linked, &FieldPath::new("type")).unwrap(),
            linked_old_type
        );
        assert_eq!(
            edit::value_at(
                &open.project,
                &source_linked,
                &FieldPath::new("behavior_id")
            )
            .unwrap(),
            linked_old_link
        );
    }

    // Inns and skill masters have the same schema-driven attach action.
    let _ = target_table_shop;
    for table in ["inns", "skill_masters"] {
        let key = project
            .tables
            .get(table)
            .and_then(|records| records.keys().next())
            .unwrap_or_else(|| panic!("a {table} record"))
            .clone();
        let doc = DocKey::Record {
            table: table.to_owned(),
            key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        let button = w2_editor(&h, &doc)
            .references
            .attach_button
            .unwrap_or_else(|| panic!("Attach to NPC button on {table}"));
        assert_eq!(h.ui()[button].caption(), "Attach to NPC\u{2026}");
    }
}

#[test]
fn r2_review_attach_to_shop_creates_new_npc_and_keeps_shop_open() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-review-attach-create", 1024, 768) else {
        eprintln!(
            "skipping r2_review_attach_to_shop_creates_new_npc_and_keeps_shop_open: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let shop_key = project
        .tables
        .get("shops")
        .and_then(|records| records.keys().next())
        .expect("a shop")
        .clone();
    let shop_name = display::record_name(&project, "shops", &shop_key);
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    settle(&mut h);
    let button = w2_editor(&h, &shop_doc)
        .references
        .attach_button
        .expect("Attach to NPC button on the shop");
    h.click_widget(button);
    settle(&mut h);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Attach opens the NPC picker");
    h.type_text("Review Bob");
    settle(&mut h);
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("attach picker entries")
        .to_vec();
    let create = entries
        .iter()
        .find(|entry| entry.create_name.as_deref() == Some("Review Bob"))
        .unwrap_or_else(|| panic!("new name offers Create: {entries:?}"));
    assert_eq!(create.label, "Create \"Review Bob\"\u{2026}");
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);

    let (npc_key, npc_record) = {
        let open = h.app().open.as_ref().unwrap();
        let found = open
            .project
            .tables
            .get("npcs")
            .expect("npcs")
            .iter()
            .find(|(_, record)| {
                matches!(record.get("name"), Some(Value::Str(name)) if name == "Review Bob")
            })
            .expect("the typed name creates an NPC");
        assert_eq!(
            found.1.get("type"),
            Some(&Value::Enum("Shop".to_owned())),
            "the new NPC's type is Shop"
        );
        assert_eq!(
            found.1.get("behavior_id"),
            Some(&Value::Ref(RefValue::Key(shop_key.clone()))),
            "the new NPC links to the shop"
        );
        (found.0.clone(), found.1.clone())
    };
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Review Bob") && message.contains(&shop_name) && message.contains("Shop"),
        "the status bar names the NPC, type and shop: {message}"
    );
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(shop_doc.panel_id().as_str()),
        "the shop stays open after creating the NPC"
    );

    // Undo removes the created NPC in one step, redo restores it unchanged.
    h.focus_widget(button);
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    assert!(
        !h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .tables
            .get("npcs")
            .unwrap()
            .contains_key(&npc_key),
        "undo removes the NPC created with the attachment"
    );
    press_redo(&mut h);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project.tables.get("npcs").unwrap().get(&npc_key),
            Some(&npc_record),
            "redo restores the created NPC"
        );
    }
}

#[test]
fn r2_records_returning_to_a_tab_restores_field_cell_caret_and_scroll() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-return", 1024, 768) else {
        eprintln!(
            "skipping r2_records_returning_to_a_tab_restores_field_cell_caret_and_scroll: test data is missing"
        );
        return;
    };
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 600)
    };
    settle(&mut h);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let item_key = project
        .tables
        .get("items")
        .and_then(|records| records.keys().next())
        .expect("an item")
        .clone();
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    // First open focuses the first field.
    let first_name = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    assert!(
        h.has_focus(first_name),
        "first open focuses the first field"
    );

    let weight_path = FieldPath::new("weight");
    let weight_spin = match w2_editor(&h, &doc).fields.get(&weight_path) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("weight binding: {other:?}"),
    };
    let general_scroll = doc_tab_scroll(&h, &doc, "General");
    h.focus_widget(weight_spin);
    settle(&mut h);
    h.ui()[weight_spin].set_caret(1);
    h.ui()[general_scroll].set_scroll_position(Point::new(0, 80));
    settle(&mut h);
    let saved_scroll = h.ui()[general_scroll].scroll_position();
    assert!(
        saved_scroll.y > 0,
        "the General tab scrolls: {saved_scroll:?}"
    );
    h.ui()[weight_spin].set_caret(1);

    // Switch to another editor tab and back: field, caret and scroll return.
    select_doc_tab(&mut h, &doc, "Stats");
    settle(&mut h);
    select_doc_tab(&mut h, &doc, "General");
    settle(&mut h);
    assert!(
        h.has_focus(weight_spin),
        "returning to the General tab restores the focused field"
    );
    assert_eq!(
        h.ui()[weight_spin].caret(),
        1,
        "returning to the tab restores the text caret"
    );
    assert_eq!(
        h.ui()[general_scroll].scroll_position(),
        saved_scroll,
        "returning to the tab restores the scroll position"
    );

    // Switch to another document and back: the same place is restored.
    let other_key = project
        .tables
        .get("spells")
        .and_then(|records| records.keys().next())
        .expect("a spell")
        .clone();
    let other = DocKey::Record {
        table: "spells".to_owned(),
        key: other_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(other.clone())));
    settle(&mut h);
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    settle(&mut h);
    assert!(
        h.has_focus(weight_spin),
        "returning to the document restores the field"
    );
    assert_eq!(h.ui()[weight_spin].caret(), 1);
    assert_eq!(h.ui()[general_scroll].scroll_position(), saved_scroll);

    // Return to the document again after moving focus elsewhere: not the first field.
    h.send(Msg::Document(DocumentMsg::Activate(other.clone())));
    settle(&mut h);
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    settle(&mut h);
    assert!(h.has_focus(weight_spin));
    assert!(!h.has_focus(first_name), "first field only on first open");

    // Grid cell returns too.
    let npc_key = first_npc_key(&project);
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    settle(&mut h);
    select_doc_tab(&mut h, &npc_doc, "Drops");
    settle(&mut h);
    let grid_path = FieldPath::new("drops[0].drops");
    let grid = w2_editor(&h, &npc_doc)
        .grids
        .get(&grid_path)
        .expect("drops grid")
        .grid;
    let rows = h.ui()[grid].rows();
    if rows > 0 {
        h.ui()[grid].set_selected(Some((rows - 1, 1)));
        h.focus_widget(grid);
        settle(&mut h);
        select_doc_tab(&mut h, &npc_doc, "Combat");
        settle(&mut h);
        select_doc_tab(&mut h, &npc_doc, "Drops");
        settle(&mut h);
        assert!(
            h.has_focus(grid),
            "returning to Drops restores the grid focus"
        );
        assert_eq!(
            h.ui()[grid].caret(),
            Some((rows - 1, 1)),
            "returning restores the grid cell"
        );
    }
}

fn has_horizontal_scrollbar(
    h: &mut Harness<App>,
    scroll: bevel::Handle<bevel::ScrollBox>,
    container: bevel::Handle<bevel::Panel>,
) -> bool {
    let scroll_rect = h.widget_rect(scroll).expect("scroll box visible");
    let content_rect = h.widget_rect(container).expect("scroll content visible");
    let bar = h.ui().theme_metrics().scrollbar_size.max(0);
    let inner_w = scroll_rect.width - 4;
    let inner_h = scroll_rect.height - 4;
    let mut hbar = false;
    for _ in 0..2 {
        let v = content_rect.height > inner_h - if hbar { bar } else { 0 };
        hbar = content_rect.width > inner_w - if v { bar } else { 0 };
    }
    hbar
}

#[test]
fn r2_review_drops_tab_count_frameless_empty_text_and_no_sideways_scroll() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks)) =
            open_r2_project(&format!("r2-review-drops-{size}"), width, height)
        else {
            eprintln!(
                "skipping r2_review_drops_tab_count_frameless_empty_text_and_no_sideways_scroll: test data is missing"
            );
            return;
        };
        let project = h.app().open.as_ref().unwrap().project.clone();
        let drops_schema = project.schema("drops").expect("drops schema").clone();
        let drops_field = drops_schema
            .fields
            .iter()
            .find(|field| matches!(field.ty, FieldType::List { .. }))
            .expect("drops list field");
        let empty_npc = project
            .tables
            .get("npcs")
            .expect("npcs")
            .iter()
            .find_map(|(key, record)| {
                (drops_field.applies_to(record)
                    && project
                        .attached
                        .get("drops")
                        .and_then(|owners| owners.get(key))
                        .and_then(|records| records.first())
                        .and_then(|record| record.get("drops"))
                        .is_none_or(|value| matches!(value, Value::List(rows) if rows.is_empty())))
                .then(|| key.clone())
            })
            .unwrap_or_else(|| {
                project
                    .tables
                    .get("npcs")
                    .and_then(|records| records.keys().next().cloned())
                    .expect("an NPC")
            });
        let doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: empty_npc,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        let drops_index = w2_editor(&h, &doc)
            .tab_captions()
            .iter()
            .position(|caption| caption.starts_with("Drops"))
            .expect("Drops tab exists");
        h.send(Msg::Editor(EditorMsg::TabSelected {
            doc: doc.clone(),
            index: drops_index,
        }));
        settle(&mut h);
        {
            let editor = w2_editor(&h, &doc);
            assert_eq!(
                editor.active_tab_caption(),
                "Drops (0)",
                "{size}: the Drops tab shows its row count"
            );
            let tab = &editor.tab_layouts[drops_index];
            let section = &tab.sections[0];
            assert_eq!(section.caption, "Drops", "{size}: no bare count caption");
            assert!(
                !h.ui()[section.group].is_framed(),
                "{size}: Drops uses the frameless list group"
            );
            let cell = match &section.items[0] {
                crate::editor::record::TabItem::List(cell) => cell,
                _ => panic!("Drops contains a list"),
            };
            let empty = cell.empty_label.expect("empty drops label");
            assert!(h.ui()[empty].is_visible());
            assert_eq!(
                h.ui()[empty].caption(),
                "No drops yet. Add a row, or paste rows from a spreadsheet.",
                "{size}: empty text names the schema noun"
            );
            let scroll = editor.scroll;
            let container = tab.container;
            assert!(
                !has_horizontal_scrollbar(&mut h, scroll, container),
                "{size}: Drops has no sideways scrollbar: scroll {:?}, content {:?}",
                h.widget_rect(scroll),
                h.widget_rect(container)
            );
        }
        if size == "1024x768" {
            let general_index = w2_editor(&h, &doc)
                .tab_captions()
                .iter()
                .position(|caption| caption == "General")
                .expect("General tab exists");
            h.send(Msg::Editor(EditorMsg::TabSelected {
                doc: doc.clone(),
                index: general_index,
            }));
            settle(&mut h);
            let editor = w2_editor(&h, &doc);
            let scroll = editor.scroll;
            let container = editor.tab_layouts[general_index].container;
            assert!(
                !has_horizontal_scrollbar(&mut h, scroll, container),
                "{size}: General fits its page without a sideways scrollbar: scroll {:?}, content {:?}",
                h.widget_rect(scroll),
                h.widget_rect(container)
            );

            // Adding the first row updates the tab count.
            h.send(Msg::Editor(EditorMsg::TabSelected {
                doc: doc.clone(),
                index: drops_index,
            }));
            settle(&mut h);
            h.send(Msg::Editor(EditorMsg::InsertRow {
                doc: doc.clone(),
                path: FieldPath::new("drops[0].drops"),
            }));
            settle(&mut h);
            assert_eq!(
                w2_editor(&h, &doc).active_tab_caption(),
                "Drops (1)",
                "the Drops tab count follows the rows"
            );
        }
    }
}

fn open_bulk(h: &mut Harness<App>, table: &str) {
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::BulkEdit,
        node_key: format!("table:{table}"),
    }));
    settle(h);
    assert!(
        h.app().bulk_edit_dialog.is_some(),
        "bulk editor opens for {table}"
    );
}

fn close_bulk(h: &mut Harness<App>) {
    if h.app().bulk_edit_dialog.is_some() {
        h.send(Msg::Bulk(BulkMsg::Result(bevel::ModalResult::Cancel)));
        settle(h);
    }
}

#[test]
fn r2_records_bulk_starts_from_tree_selection_and_filter() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-bulk-tree", 1024, 768) else {
        eprintln!(
            "skipping r2_records_bulk_starts_from_tree_selection_and_filter: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let keys = m47_v1_sorted_keys(&project, "classes");
    let (key1, key2) = (keys[0].clone(), keys[1].clone());
    let tree = h.app().project_tree;
    let table_node = h.ui()[tree]
        .find("table:classes")
        .expect("Classes tree node");
    h.send(Msg::Tree(TreeMsg::Expand(table_node)));
    settle(&mut h);
    let rows: Vec<_> = [&key1, &key2]
        .iter()
        .map(|key| {
            h.ui()[tree]
                .find(&format!("record:classes:{}", key.as_str()))
                .unwrap_or_else(|| panic!("tree row for {key}"))
        })
        .collect();
    h.ui()[tree].set_selected_rows(rows);
    settle(&mut h);
    open_bulk(&mut h, "classes");
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
        let selected_keys: Vec<Key> = dialog
            .selected
            .iter()
            .filter_map(|&index| dialog.records.get(index).map(|(key, _)| key.clone()))
            .collect();
        assert_eq!(
            selected_keys,
            vec![key1.clone(), key2.clone()],
            "bulk editor starts from the tree selection"
        );
    }
    close_bulk(&mut h);

    // Tree filter carries over and starts with its matching records selected.
    let name = display::record_name(&project, "classes", &key1);
    h.ui()[tree].set_selected(None);
    m47_v1_tree_set_filter(&mut h, &name);
    open_bulk(&mut h, "classes");
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("bulk dialog");
        assert_eq!(dialog.filter_text, name);
        assert!(
            !dialog.selected.is_empty(),
            "tree filter pre-selects matching records"
        );
        for &index in &dialog.selected {
            let key = &dialog.records[index].0;
            let record_name = display::record_name(&project, "classes", key);
            assert!(
                record_name.to_lowercase().contains(&name.to_lowercase()),
                "selected record matches the tree filter: {record_name}"
            );
        }
    }
    close_bulk(&mut h);
    m47_v1_tree_clear_filter(&mut h);
}

#[test]
fn r2_records_bulk_shift_range_type_level_filters_and_number_ops_preview() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-bulk-features", 1024, 768)
    else {
        eprintln!(
            "skipping r2_records_bulk_shift_range_type_level_filters_and_number_ops_preview: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();

    // Shift-click range selection on the visible list.
    open_bulk(&mut h, "classes");
    h.send(Msg::Bulk(BulkMsg::ClearSelection));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::ToggleRow {
        row: 0,
        checked: true,
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::ToggleRowShift {
        row: 2,
        checked: true,
    }));
    settle(&mut h);
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        assert!(dialog.shown.len() >= 3);
        let expected: BTreeSet<usize> = dialog.shown[0..=2].iter().copied().collect();
        assert_eq!(
            dialog.selected, expected,
            "Shift+click selects the range from the anchor to the clicked row"
        );
    }
    close_bulk(&mut h);

    // Type and level filters (Items have schema type and level fields).
    let items = project.tables.get("items").expect("items");
    let item_schema = project.schema("items").expect("items schema");
    let type_field = item_schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::ItemType))
        })
        .expect("item type field");
    let level_field = item_schema
        .fields
        .iter()
        .find(|field| field.hints.unit.as_deref() == Some("level"))
        .expect("item level field");
    let (type_variant, level_value) = items
        .iter()
        .find_map(|(_, record)| {
            let Value::Enum(variant) = record.get(&type_field.name)? else {
                return None;
            };
            let Value::Int(level) = record.get(&level_field.name)? else {
                return None;
            };
            (*level > 0).then(|| (variant.clone(), *level))
        })
        .expect("an item with a type and level");
    open_bulk(&mut h, "items");
    let variant_index = display::enum_variants(item_schema, "ItemType")
        .iter()
        .position(|variant| variant == &type_variant)
        .expect("type variant index");
    h.send(Msg::Bulk(BulkMsg::TypeFilter(Some(variant_index))));
    settle(&mut h);
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        assert!(!dialog.shown.is_empty());
        for &index in &dialog.shown {
            let key = &dialog.records[index].0;
            assert_eq!(
                items[key].get(&type_field.name),
                Some(&Value::Enum(type_variant.clone())),
                "type filter shows only matching records"
            );
        }
    }
    h.send(Msg::Bulk(BulkMsg::TypeFilter(None)));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::LevelFilter(level_value.to_string())));
    settle(&mut h);
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        assert!(!dialog.shown.is_empty());
        for &index in &dialog.shown {
            let key = &dialog.records[index].0;
            assert_eq!(
                items[key].get(&level_field.name),
                Some(&Value::Int(level_value)),
                "level filter shows only records at that level"
            );
        }
    }
    close_bulk(&mut h);

    // Number operations: add clamps to the schema limit and the preview shows before/after.
    open_bulk(&mut h, "classes");
    h.send(Msg::Bulk(BulkMsg::SelectAll));
    settle(&mut h);
    let stat_group_path = FieldPath::new("stat_group");
    h.send(Msg::Bulk(BulkMsg::IntOp {
        path: stat_group_path.clone(),
        op: BulkNumberOp::Add,
    }));
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: stat_group_path.clone(),
        text: "99".to_owned(),
    }));
    settle(&mut h);
    {
        let (preview_handle, ok) = {
            let dialog: &BulkEditDialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
            (dialog.preview, dialog.ok_button)
        };
        let headings: Vec<String> = h.ui()[preview_handle]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        assert_eq!(
            headings,
            ["Record", "Field", "Before", "After"],
            "the preview is a real list with named columns"
        );
        let rows = preview_rows(&mut h, preview_handle);
        assert!(
            rows.iter()
                .any(|(_, field, _, after)| field == "Stat group" && after == "4"),
            "preview lists each changed record with the clamped after value: {rows:?}"
        );
        assert!(rows.len() >= 2, "preview lists every changed row: {rows:?}");
        assert!(h.ui()[ok].is_enabled());
    }
    h.send(Msg::Bulk(BulkMsg::Apply));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let classes = open.project.tables.get("classes").unwrap();
        for (_, record) in classes {
            assert_eq!(record.get("stat_group"), Some(&Value::Int(4)));
        }
    }

    // Percent and subtract operate on each record's own value within limits.
    let (key1, old_str) = {
        let classes = project.tables.get("classes").unwrap();
        classes
            .iter()
            .find_map(|(key, record)| match record.get("str") {
                Some(Value::Int(value)) if *value != 0 => Some((key.clone(), *value)),
                _ => None,
            })
            .expect("a class with a nonzero STR")
    };
    let class_name = display::record_name(&project, "classes", &key1);
    open_bulk(&mut h, "classes");
    h.send(Msg::Bulk(BulkMsg::Filter(class_name.clone())));
    settle(&mut h);
    let row = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let record_index = dialog
            .records
            .iter()
            .position(|(key, _)| key == &key1)
            .expect("class listed");
        dialog
            .shown
            .iter()
            .position(|&shown| shown == record_index)
            .expect("filtered class shown")
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
    settle(&mut h);
    // Wait: the bulk dialog reads live project records (stat_group changed only), str is unchanged.
    let str_path = FieldPath::new("str");
    h.send(Msg::Bulk(BulkMsg::IntOp {
        path: str_path.clone(),
        op: BulkNumberOp::Percent,
    }));
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: str_path.clone(),
        text: "50".to_owned(),
    }));
    settle(&mut h);
    let expected_percent = old_str + old_str * 50 / 100;
    {
        let preview_handle = h.app().bulk_edit_dialog.as_ref().expect("dialog").preview;
        let rows = preview_rows(&mut h, preview_handle);
        assert!(
            rows.iter().any(|(_, field, before, after)| {
                field == "STR"
                    && before == &old_str.to_string()
                    && after == &expected_percent.to_string()
            }),
            "percent preview shows before and after in separate columns: {rows:?}"
        );
    }
    h.send(Msg::Bulk(BulkMsg::IntOp {
        path: str_path.clone(),
        op: BulkNumberOp::Subtract,
    }));
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: str_path.clone(),
        text: "999999".to_owned(),
    }));
    settle(&mut h);
    {
        let preview_handle = h.app().bulk_edit_dialog.as_ref().expect("dialog").preview;
        let rows = preview_rows(&mut h, preview_handle);
        assert!(
            rows.iter().any(|(_, field, before, after)| {
                field == "STR" && before == &old_str.to_string() && after == "0"
            }),
            "subtract clamps at the lower limit: {rows:?}"
        );
    }
    close_bulk(&mut h);
}

#[test]
fn r2_review_bulk_typing_keyboard_operation_and_preview_format() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-review-bulk-keys", 1024, 768) else {
        eprintln!(
            "skipping r2_review_bulk_typing_keyboard_operation_and_preview_format: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let classes = project.tables.get("classes").expect("classes");
    let str_field = project
        .schema("classes")
        .and_then(|schema| schema.field("str"))
        .expect("class STR field");
    let FieldType::Int { max: str_max, .. } = str_field.ty else {
        panic!("STR is an int field");
    };
    let (key1, old_str) = classes
        .iter()
        .find_map(|(key, record)| match record.get("str") {
            Some(Value::Int(value)) if *value > 0 && *value + 5 <= str_max => {
                Some((key.clone(), *value))
            }
            _ => None,
        })
        .expect("a class with room to add and subtract");
    let class_name = display::record_name(&project, "classes", &key1);

    open_bulk(&mut h, "classes");
    // Field rows are 26 px high and the preview has room for at least 8 rows.
    {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let y0 = h
            .widget_rect(dialog.fields[0].label)
            .expect("first field label")
            .y;
        let y1 = h
            .widget_rect(dialog.fields[1].label)
            .expect("second field label")
            .y;
        assert_eq!(y1 - y0, 26, "bulk field rows are 26 px high");
        let preview = dialog.preview;
        let rect = h.widget_rect(preview).expect("preview visible");
        let row_height = h.ui()[preview].fixed_row_height().unwrap_or(18);
        assert!(
            rect.height >= row_height * 8,
            "preview has room for at least 8 rows: {rect:?}, row {row_height}"
        );
    }
    h.send(Msg::Bulk(BulkMsg::Filter(class_name.clone())));
    settle(&mut h);
    let row = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let record_index = dialog
            .records
            .iter()
            .position(|(key, _)| key == &key1)
            .expect("class listed");
        dialog
            .shown
            .iter()
            .position(|&shown| shown == record_index)
            .expect("class shown")
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
    settle(&mut h);
    let str_path = FieldPath::new("str");
    let (str_edit, op_combo, preview) = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let BulkWidget::Int { edit } = &dialog
            .fields
            .iter()
            .find(|row| row.path == str_path)
            .expect("STR row")
            .widget
        else {
            panic!("STR is an int edit");
        };
        (
            *edit,
            dialog.number_ops.get(&str_path).copied().expect("op combo"),
            dialog.preview,
        )
    };
    // Picking Add with the keyboard clears the field instead of leaving the
    // record's current value in it.
    assert_eq!(h.ui()[str_edit].text(), old_str.to_string());
    h.focus_widget(op_combo);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(h.ui()[op_combo].selected(), Some(1), "Down picks Add");
    assert_eq!(
        h.ui()[str_edit].text(),
        "",
        "Add starts with an empty field"
    );
    assert!(
        preview_rows(&mut h, preview).is_empty(),
        "no stale preview before an amount is typed"
    );

    // Real typing updates the field and the preview together.
    h.focus_widget(str_edit);
    h.type_text("5");
    settle(&mut h);
    assert_eq!(h.ui()[str_edit].text(), "5");
    {
        let rows = preview_rows(&mut h, preview);
        assert_eq!(
            rows,
            vec![(
                class_name.clone(),
                "STR".to_owned(),
                old_str.to_string(),
                (old_str + 5).to_string(),
            )],
            "preview rows line up record, field, before and after"
        );
    }
    // Changing the operation after typing clears the field and preview again.
    h.focus_widget(op_combo);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        h.ui()[op_combo].selected(),
        Some(2),
        "Down again picks Subtract"
    );
    assert_eq!(
        h.ui()[str_edit].text(),
        "",
        "changing operation clears the field"
    );
    assert!(
        preview_rows(&mut h, preview).is_empty(),
        "the old Add preview is gone"
    );
    h.focus_widget(str_edit);
    h.type_text("1");
    settle(&mut h);
    assert_eq!(h.ui()[str_edit].text(), "1");
    {
        let rows = preview_rows(&mut h, preview);
        assert_eq!(
            rows,
            vec![(
                class_name.clone(),
                "STR".to_owned(),
                old_str.to_string(),
                (old_str - 1).to_string(),
            )],
            "subtract preview matches the typed amount"
        );
    }
    let ok = h.app().bulk_edit_dialog.as_ref().expect("dialog").ok_button;
    h.focus_widget(ok);
    h.press_key(InputKey::Space, Modifiers::NONE);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        assert_eq!(
            open.project.tables["classes"][&key1].get("str"),
            Some(&Value::Int(old_str - 1)),
            "the applied value equals the preview"
        );
    }

    // Select all classes and clamp to a schema limit: preview lines line up,
    // and the records already at the limit are counted.
    let current_project = h.app().open.as_ref().unwrap().project.clone();
    let current_classes = current_project.tables.get("classes").expect("classes");
    let schema = current_project.schema("classes").expect("classes schema");
    let candidate = schema
        .fields
        .iter()
        .filter(|field| {
            !field.reserved
                && !field.role(&Role::Name)
                && !field.role(&Role::Id)
                && field.reference.is_none()
                && field.hints.widget.is_none()
        })
        .find_map(|field| {
            let FieldType::Int { min, max } = field.ty else {
                return None;
            };
            let at_min = current_classes
                .values()
                .filter(
                    |record| matches!(record.get(&field.name), Some(Value::Int(v)) if *v == min),
                )
                .count();
            let at_max = current_classes
                .values()
                .filter(
                    |record| matches!(record.get(&field.name), Some(Value::Int(v)) if *v == max),
                )
                .count();
            if at_min > 0 {
                Some((field.name.clone(), BulkNumberOp::Subtract, at_min))
            } else if at_max > 0 {
                Some((field.name.clone(), BulkNumberOp::Add, at_max))
            } else {
                None
            }
        })
        .expect("a class int field with a record already at a limit");
    let (limit_field, limit_op, at_limit) = candidate;
    open_bulk(&mut h, "classes");
    h.send(Msg::Bulk(BulkMsg::SelectAll));
    settle(&mut h);
    let limit_col = display::field_label(
        &current_project
            .schema("classes")
            .expect("classes schema")
            .field(&limit_field)
            .expect("limit field")
            .clone(),
    );
    let limit_path = FieldPath::new(limit_field);
    h.send(Msg::Bulk(BulkMsg::IntOp {
        path: limit_path.clone(),
        op: limit_op,
    }));
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: limit_path,
        text: "999999".to_owned(),
    }));
    settle(&mut h);
    let preview_handle = h.app().bulk_edit_dialog.as_ref().expect("dialog").preview;
    let rows = preview_rows(&mut h, preview_handle);
    let change_rows: Vec<_> = rows
        .iter()
        .filter(|(_, field, _, _)| !field.is_empty())
        .collect();
    assert!(
        change_rows.len() >= 2,
        "preview lists changes in the list columns: {rows:?}"
    );
    assert!(
        change_rows
            .iter()
            .all(|(_, field, before, after)| field == &limit_col
                && !before.is_empty()
                && !after.is_empty()),
        "each preview row has field, before and after cells: {rows:?}"
    );
    let noun = if at_limit == 1 {
        "record stays"
    } else {
        "records stay"
    };
    assert!(
        rows.iter().any(|(caption, _, _, _)| caption
            .contains(&format!("{at_limit} {noun} the same because of a limit."))),
        "preview counts records left unchanged by the limit: {rows:?}"
    );
    close_bulk(&mut h);
}

#[test]
fn r2_records_bulk_applies_fields_from_the_edited_record() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-bulk-applies", 1024, 768) else {
        eprintln!(
            "skipping r2_records_bulk_applies_fields_from_the_edited_record: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let npc_schema = project.schema("npcs").expect("npcs schema");
    let hp_field = npc_schema.field("hp").expect("hp field");
    let type_field = npc_schema.field("type").expect("type field");
    let npcs = project.tables.get("npcs").expect("npcs");
    let (npc_key, old_record) = npcs
        .iter()
        .find(|(_, record)| !hp_field.applies_to(record))
        .expect("an NPC where hp does not apply");
    let old_type = match old_record.get(&type_field.name) {
        Some(Value::Enum(variant)) => variant.clone(),
        other => panic!("npc type enum: {other:?}"),
    };
    let FieldType::Enum { name: enum_name } = &type_field.ty else {
        panic!("npc type enum field");
    };
    let variants = display::enum_variants(npc_schema, enum_name);
    let target_variant = variants
        .iter()
        .enumerate()
        .find_map(|(index, variant)| {
            let mut probe = old_record.clone();
            probe.insert(type_field.name.clone(), Value::Enum(variant.clone()));
            (hp_field.applies_to(&probe) && variant != &old_type)
                .then_some((index, variant.clone()))
        })
        .expect("a combat NPC type");
    let old_hp = match old_record.get(&hp_field.name) {
        Some(Value::Int(value)) => *value,
        _ => 0,
    };
    let npc_name = display::record_name(&project, "npcs", npc_key);
    open_bulk(&mut h, "npcs");
    h.send(Msg::Bulk(BulkMsg::Filter(npc_name)));
    settle(&mut h);
    let shown_row = {
        let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
        let record_index = dialog
            .records
            .iter()
            .position(|(key, _)| key == npc_key)
            .expect("npc listed");
        dialog
            .shown
            .iter()
            .position(|&shown| shown == record_index)
            .expect("filtered npc shown")
    };
    h.send(Msg::Bulk(BulkMsg::ToggleRow {
        row: shown_row,
        checked: true,
    }));
    settle(&mut h);
    {
        let state = {
            let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
            dialog
                .fields
                .iter()
                .find(|row| row.path.as_str() == "hp")
                .expect("hp row")
                .state
        };
        assert_eq!(
            h.ui()[state].caption(),
            "Not used",
            "hp starts inactive for a non-combat NPC"
        );
    }
    h.send(Msg::Bulk(BulkMsg::Enum {
        path: FieldPath::new("type"),
        row: Some(target_variant.0),
    }));
    settle(&mut h);
    {
        let (state, edit) = {
            let dialog = h.app().bulk_edit_dialog.as_ref().expect("dialog");
            let hp_row = dialog
                .fields
                .iter()
                .find(|row| row.path.as_str() == "hp")
                .expect("hp row");
            let BulkWidget::Int { edit } = &hp_row.widget else {
                panic!("hp bulk widget is int");
            };
            (hp_row.state, *edit)
        };
        assert_ne!(
            h.ui()[state].caption(),
            "Not used",
            "hp becomes usable after the type draft"
        );
        assert!(h.ui()[edit].is_enabled());
    }
    let new_hp = old_hp.max(0) + 7;
    h.send(Msg::Bulk(BulkMsg::IntText {
        path: FieldPath::new("hp"),
        text: new_hp.to_string(),
    }));
    settle(&mut h);
    h.send(Msg::Bulk(BulkMsg::Apply));
    settle(&mut h);
    let open = h.app().open.as_ref().unwrap();
    let record = &open.project.tables.get("npcs").unwrap()[npc_key];
    assert_eq!(
        record.get("type"),
        Some(&Value::Enum(target_variant.1)),
        "the type edit applied"
    );
    assert_eq!(
        record.get("hp"),
        Some(&Value::Int(new_hp)),
        "the field made applicable by the edited type applied in the same step"
    );
}

#[test]
fn r2_records_master_detail_invalid_row_stays_findable_with_typed_text() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-md-invalid", 1100, 720) else {
        eprintln!(
            "skipping r2_records_master_detail_invalid_row_stays_findable_with_typed_text: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let Some((master_key, _)) = project.tables.get("skill_masters").and_then(|records| {
        records.iter().find_map(|(key, record)| {
            let count = match record.get("skills") {
                Some(Value::List(rows)) => rows.len(),
                _ => 0,
            };
            (count >= 2).then(|| (key.clone(), count))
        })
    }) else {
        eprintln!(
            "skipping r2_records_master_detail_invalid_row_stays_findable_with_typed_text: no skill master with two skills"
        );
        return;
    };
    let doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: master_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let list_path = FieldPath::new("skills");
    let price_path = FieldPath::new("skills[0].price");
    let (grid, price_spin) = {
        let editor = w2_editor(&h, &doc);
        let grid = editor.grids.get(&list_path).expect("skills grid").grid;
        let price = match editor.fields.get(&price_path) {
            Some(FieldBinding::IntSpin { widget }) => *widget,
            other => panic!("price binding: {other:?}"),
        };
        (grid, price)
    };
    h.focus_widget(price_spin);
    h.ui()[price_spin].set_text("abc");
    h.send(Msg::Editor(EditorMsg::SpinText {
        doc: doc.clone(),
        path: price_path.clone(),
        text: "abc".to_owned(),
    }));
    settle(&mut h);
    assert!(
        w2_editor(&h, &doc).field_errors.contains_key(&price_path),
        "invalid text in the first skill's row is recorded"
    );

    // Select the second skill row: the error must stay with row 0.
    h.ui()[grid].set_selected(Some((1, 0)));
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: list_path.clone(),
        row: 1,
    }));
    settle(&mut h);
    assert!(crate::editor::record::has_invalid_input(&w2_editor(
        &h, &doc
    )));
    assert_eq!(h.ui()[grid].caret().map(|(row, _)| row), Some(1));

    // Save focuses the invalid row and restores its typed invalid text.
    h.send(Msg::Menu(MenuMsg::Save));
    settle(&mut h);
    let editor = w2_editor(&h, &doc);
    assert_eq!(
        h.ui()[grid].caret().map(|(row, _)| row),
        Some(0),
        "saving jumps back to the invalid skill row"
    );
    let price_path0 = FieldPath::new("skills[0].price");
    let (widget_id, text) = match editor.fields.get(&price_path0) {
        Some(FieldBinding::IntSpin { widget }) => (widget.id(), h.ui()[*widget].text().to_owned()),
        other => panic!("restored price binding: {other:?}"),
    };
    assert_eq!(
        h.ui().focused(),
        Some(widget_id),
        "the first invalid detail field is focused"
    );
    assert_eq!(text, "abc", "the kept invalid text comes back with its row");
}

#[test]
fn r2_records_renaming_a_key_keeps_undo_references_valid() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-rename-undo", 1024, 768) else {
        eprintln!(
            "skipping r2_records_renaming_a_key_keeps_undo_references_valid: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let Some((item_key, old_class, new_class)) = project.tables.get("items").and_then(|items| {
        items.iter().find_map(|(item_key, record)| {
            let Some(Value::Ref(RefValue::Key(old_class))) = record.get("class_requirement") else {
                return None;
            };
            let new_class = project
                .tables
                .get("classes")?
                .keys()
                .find(|key| *key != old_class)
                .cloned()?;
            Some((item_key.clone(), old_class.clone(), new_class))
        })
    }) else {
        eprintln!(
            "skipping r2_records_renaming_a_key_keeps_undo_references_valid: no item class reference"
        );
        return;
    };
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    let target = RecordRef::new("items", item_key.clone());
    let class_path = FieldPath::new("class_requirement");
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    // Change the reference from the old class to the new class in the item.
    h.send(Msg::Ref(RefMsg::OpenPicker {
        doc: doc.clone(),
        path: class_path.clone(),
        filter: None,
    }));
    settle(&mut h);
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("class picker entries")
        .to_vec();
    let row = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&new_class))
        .expect("new class listed");
    h.send(Msg::Ref(RefMsg::Picked(row)));
    settle(&mut h);
    assert_eq!(
        edit::value_at(
            &h.app().open.as_ref().unwrap().project,
            &target,
            &class_path
        )
        .unwrap(),
        Value::Ref(RefValue::Key(new_class.clone()))
    );

    // Rename the old class key, then undo the reference change.
    let renamed = Key::new(format!("{}_renamed", old_class.as_str())).expect("valid key");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("record:classes:{}", old_class.as_str()),
    }));
    settle(&mut h);
    let dialog = h.app().rename_key_dialog.as_ref().expect("rename dialog");
    let edit_handle = dialog.edit;
    let ok = dialog.ok;
    h.focus_widget(edit_handle);
    h.ui()[edit_handle].select_all();
    h.ui()[edit_handle].set_text(renamed.as_str());
    h.send(Msg::Tree(TreeMsg::RenameKeyText(renamed.to_string())));
    settle(&mut h);
    h.click_widget(ok);
    settle(&mut h);
    assert!(!h.app().open.as_ref().unwrap().project.tables["classes"].contains_key(&old_class));

    // Focus the item document and undo the last item edit.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    settle(&mut h);
    h.focus_widget(match w2_editor(&h, &doc).fields.get(&class_path) {
        Some(FieldBinding::Ref { field }) => field.focus,
        other => panic!("class ref binding: {other:?}"),
    });
    h.press_key(InputKey::Char('z'), command_modifiers());
    settle(&mut h);
    let value = edit::value_at(
        &h.app().open.as_ref().unwrap().project,
        &target,
        &class_path,
    )
    .unwrap();
    assert_eq!(
        value,
        Value::Ref(RefValue::Key(renamed.clone())),
        "undo uses the renamed key instead of bringing back the old key"
    );
}

#[test]
fn r2_records_reference_focus_typing_and_plain_wording() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-focus-wording", 1024, 768)
    else {
        eprintln!(
            "skipping r2_records_reference_focus_typing_and_plain_wording: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let shop_key = project
        .tables
        .get("shops")
        .and_then(|records| records.keys().next())
        .expect("a shop")
        .clone();
    let npc_key = first_npc_key(&project);
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: FieldPath::new("type"),
        row: enum_row(&project, "npcs", "NpcType", "Shop"),
    }));
    settle(&mut h);
    let field = ref_field_binding(h.app(), &doc, &FieldPath::new("behavior_id"));
    assert!(
        h.ui()[field.link].hint().is_empty(),
        "ref link has no tooltip: {}",
        h.ui()[field.link].hint()
    );
    assert!(
        h.ui()[field.link]
            .accessible_description()
            .is_some_and(|text| !text.is_empty()),
        "ref link keeps its accessible description"
    );
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open());
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("shop entries")
        .to_vec();
    let row = entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&shop_key))
        .expect("shop listed");
    h.send(Msg::Ref(RefMsg::Picked(row)));
    settle(&mut h);
    assert!(
        h.has_focus(field.focus),
        "focus returns to the reference field frame, not the link"
    );
    h.press_key(InputKey::Char('a'), Modifiers::NONE);
    assert!(
        h.ui()[pick].is_open(),
        "typing after a pick opens the picker again"
    );
    assert_eq!(h.ui()[pick].filter(), "a");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    settle(&mut h);
    assert!(h.has_focus(field.focus));

    // A polymorphic field with no target names the field and record without raw jargon.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: FieldPath::new("type"),
        row: enum_row(&project, "npcs", "NpcType", "Friendly"),
    }));
    settle(&mut h);
    let field = ref_field_binding(h.app(), &doc, &FieldPath::new("behavior_id"));
    let reason = h.ui()[field.none].caption().to_owned();
    assert!(
        reason.contains("Friendly"),
        "reason names the type: {reason}"
    );
    for raw in ["no table", "type", "behavior_id"] {
        assert!(
            !reason.to_lowercase().contains(raw),
            "disabled reason has no developer wording ({raw}): {reason}"
        );
    }
}

#[test]
fn r2_records_graphic_picker_filter_focus_no_preselection_and_unused_only() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-gfx-picker", 1024, 768) else {
        eprintln!(
            "skipping r2_records_graphic_picker_filter_focus_no_preselection_and_unused_only: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let Some(item_key) = project.tables.get("items").and_then(|items| {
        items.iter().find_map(|(key, record)| {
            matches!(record.get("graphic_id"), None | Some(Value::Int(0))).then(|| key.clone())
        })
    }) else {
        eprintln!(
            "skipping r2_records_graphic_picker_filter_focus_no_preselection_and_unused_only: no item with unset graphic"
        );
        return;
    };
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    let path = FieldPath::new("graphic_id");
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    h.send(Msg::Gfx(GfxMsg::OpenPicker { doc, path }));
    settle(&mut h);
    let (filter_edit, list, checkbox) = {
        let picker = h.app().gfx_picker.as_ref().expect("picker open");
        (picker.filter_edit, picker.list, picker.unused_only_check)
    };
    assert!(
        h.has_focus(filter_edit),
        "typing goes to the picker filter box"
    );
    assert!(
        h.ui()[list].selected().is_none(),
        "an unset graphic starts with nothing preselected"
    );
    h.type_text("1");
    settle(&mut h);
    {
        let (filter, list) = {
            let picker = h.app().gfx_picker.as_ref().expect("picker open");
            (picker.filter.clone(), picker.list)
        };
        assert_eq!(filter, "1", "typing filters the picker");
        assert!(
            h.ui()[list].selected().is_none(),
            "filtering with nothing selected does not preselect the first row"
        );
    }
    h.send(Msg::Gfx(GfxMsg::PickerFilter(String::new())));
    settle(&mut h);
    h.click_widget(checkbox);
    settle(&mut h);
    let ids = project.gfx_ids("gfx023");
    let entries = gfx_lib::group_entries("gfx023", &ids);
    let mut cache = MapUsageCache::new();
    let usage = crate::gfx_doc::usage_map(&project, "gfx023", &mut cache);
    let unused_count = entries
        .iter()
        .filter(|entry| !usage.contains_key(&entry.id))
        .count();
    {
        let (unused_only, list) = {
            let picker = h.app().gfx_picker.as_ref().expect("picker open");
            (picker.unused_only, picker.list)
        };
        assert!(unused_only, "Unused only toggles on");
        assert_eq!(
            h.ui()[list].len(),
            unused_count,
            "Unused only shows just graphics no record uses"
        );
    }
}

type R5TypingPauseFixture = (Harness<App>, TempDir, TestHooks, Key, Key, Key, Key);

fn open_r5_typing_pause_project(label: &str) -> Option<R5TypingPauseFixture> {
    use eostudio_core::project::{QuestDialect, QuestSource};
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config");
    let (npc_key, other_npc, shop_key, quest_key) = super::fixture::prepare_client_project(
        &server,
        &client_dir,
        &project_dir,
        "R5 Typing Pause Project",
        |project| {
            let shop_key = project
                .tables
                .get("shops")
                .and_then(|shops| shops.keys().next())
                .expect("a shop")
                .clone();
            let mut npc_keys = project.tables.get("npcs").expect("npcs").keys().cloned();
            let npc_key = npc_keys.next().expect("an NPC");
            let other_npc = npc_keys.next().expect("a second NPC");
            {
                let record = project
                    .tables
                    .get_mut("npcs")
                    .unwrap()
                    .get_mut(&npc_key)
                    .expect("the NPC record");
                record.insert("name".into(), Value::Str("Old Keeper".into()));
                record.insert("type".into(), Value::Enum("Shop".into()));
                record.insert(
                    "behavior_id".into(),
                    Value::Ref(RefValue::Key(shop_key.clone())),
                );
            }
            {
                let record = project
                    .tables
                    .get_mut("npcs")
                    .unwrap()
                    .get_mut(&other_npc)
                    .expect("the second NPC record");
                record.insert("name".into(), Value::Str("Other NPC".into()));
            }
            let quest_key = Key::new("r5_typing_pause").expect("quest key");
            let source = format!(
                "Main\n{{\n\tquestname \"Keeper Quest\"\n\tversion 2\n}}\n\nstate Begin\n{{\n\trule KilledNpcs(@npc:{}, 1) goto Done\n\taction End()\n}}\n\nstate Done\n{{\n\taction End()\n}}\n",
                npc_key.as_str()
            );
            project.insert_quest(
                quest_key.clone(),
                QuestSource {
                    dialect: QuestDialect::Original,
                    text: source,
                },
            );
            (npc_key, other_npc, shop_key, quest_key)
        },
    );
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    h.paint();
    Some((h, temp, hooks, npc_key, other_npc, shop_key, quest_key))
}

#[test]
fn r5_typing_pause_refreshes_compare_attached_shop_and_quest_after_npc_rename() {
    let Some((mut h, _temp, _hooks, npc_key, other_npc, shop_key, quest_key)) =
        open_r5_typing_pause_project("r5-typing-pause-surfaces")
    else {
        eprintln!(
            "skipping r5_typing_pause_refreshes_compare_attached_shop_and_quest_after_npc_rename: test data is missing"
        );
        return;
    };
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    let quest_doc = DocKey::Quest(quest_key);
    let compare_doc = DocKey::Compare {
        table: "npcs".to_owned(),
        left: npc_key,
        right: other_npc,
    };
    for doc in [
        npc_doc.clone(),
        shop_doc.clone(),
        quest_doc.clone(),
        compare_doc.clone(),
    ] {
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        settle(&mut h);
    }
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    settle(&mut h);
    let compare_name = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == compare_doc)
            .and_then(|document| document.compare.as_ref())
            .and_then(|compare| {
                compare
                    .rows
                    .iter()
                    .find(|row| row.label == "Name" && row.right == "Other NPC")
                    .map(|row| row.left.clone())
            })
            .expect("compare Name row")
    };
    assert_eq!(compare_name(&h), "Old Keeper");

    let name_edit = match w2_editor(&h, &npc_doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("npc name binding: {other:?}"),
    };
    h.focus_widget(name_edit);
    h.ui()[name_edit].select_all();
    h.type_text("New Keeper");
    settle(&mut h);
    assert_eq!(
        compare_name(&h),
        "Old Keeper",
        "the fast per-key path leaves the compare tab for the pause refresh"
    );

    h.run_timers_after(Duration::from_millis(350));
    settle(&mut h);
    assert_eq!(
        compare_name(&h),
        "New Keeper",
        "the pause refresh updates the open Compare tab"
    );
    let shop_captions = w2_editor(&h, &shop_doc).references.captions.clone();
    assert!(
        shop_captions
            .iter()
            .any(|caption| caption.contains("New Keeper")),
        "the open attached shop shows the new NPC name: {shop_captions:?}"
    );
    assert!(
        !shop_captions
            .iter()
            .any(|caption| caption.contains("Old Keeper")),
        "the old NPC name is gone from the shop: {shop_captions:?}"
    );
    let quest_memo = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == quest_doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.memo)
        .expect("quest document open");
    let chips = h.ui()[quest_memo].chips();
    assert!(
        chips
            .iter()
            .any(|chip| chip.label.as_deref() == Some("New Keeper")),
        "the open quest naming the NPC shows its new name: {chips:?}"
    );
    assert!(
        !chips
            .iter()
            .any(|chip| chip.label.as_deref() == Some("Old Keeper")),
        "the old NPC name is gone from the quest: {chips:?}"
    );
}

#[test]
fn r5_typing_tab_change_flushes_pending_pause_refresh() {
    let Some((mut h, _temp, _hooks, npc_key, other_npc, shop_key, _quest_key)) =
        open_r5_typing_pause_project("r5-typing-tab-flush")
    else {
        eprintln!(
            "skipping r5_typing_tab_change_flushes_pending_pause_refresh: test data is missing"
        );
        return;
    };
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    let compare_doc = DocKey::Compare {
        table: "npcs".to_owned(),
        left: npc_key,
        right: other_npc,
    };
    for doc in [npc_doc.clone(), shop_doc.clone(), compare_doc.clone()] {
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        settle(&mut h);
    }
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    settle(&mut h);
    let name_edit = match w2_editor(&h, &npc_doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("npc name binding: {other:?}"),
    };
    h.focus_widget(name_edit);
    h.ui()[name_edit].select_all();
    h.type_text("Tab Keeper");
    settle(&mut h);
    let compare_name = |h: &Harness<App>| {
        h.app()
            .documents
            .iter()
            .find(|document| document.key == compare_doc)
            .and_then(|document| document.compare.as_ref())
            .and_then(|compare| {
                compare
                    .rows
                    .iter()
                    .find(|row| row.label == "Name" && row.right == "Other NPC")
                    .map(|row| row.left.clone())
            })
            .expect("compare Name row")
    };
    assert_eq!(compare_name(&h), "Old Keeper");
    h.send(Msg::Document(DocumentMsg::Activate(shop_doc)));
    settle(&mut h);
    assert_eq!(
        compare_name(&h),
        "Tab Keeper",
        "switching tabs flushes the pending pause refresh first"
    );
}

#[test]
fn r5_typing_pause_refresh_keeps_caret_and_selection() {
    let Some((mut h, _temp, _hooks, npc_key, other_npc, _shop_key, _quest_key)) =
        open_r5_typing_pause_project("r5-typing-pause-caret")
    else {
        eprintln!(
            "skipping r5_typing_pause_refresh_keeps_caret_and_selection: test data is missing"
        );
        return;
    };
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let compare_doc = DocKey::Compare {
        table: "npcs".to_owned(),
        left: npc_key,
        right: other_npc,
    };
    for doc in [npc_doc.clone(), compare_doc.clone()] {
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        settle(&mut h);
    }
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    settle(&mut h);
    let name_edit = match w2_editor(&h, &npc_doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("npc name binding: {other:?}"),
    };
    h.focus_widget(name_edit);
    h.ui()[name_edit].select_all();
    h.type_text("Caret Keeper");
    h.ui()[name_edit].set_selection(1, 5);
    settle(&mut h);
    h.run_timers_after(Duration::from_millis(350));
    settle(&mut h);
    let compare_name = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == compare_doc)
        .and_then(|document| document.compare.as_ref())
        .and_then(|compare| {
            compare
                .rows
                .iter()
                .find(|row| row.label == "Name" && row.right == "Other NPC")
                .map(|row| row.left.clone())
        })
        .expect("compare Name row");
    assert_eq!(
        compare_name, "Caret Keeper",
        "the pause refresh ran the full refresh"
    );
    assert!(
        h.has_focus(name_edit),
        "the pause refresh keeps focus in the name field"
    );
    assert_eq!(
        h.ui()[name_edit].text(),
        "Caret Keeper",
        "the pause refresh keeps the typed text"
    );
    assert_eq!(
        h.ui()[name_edit].caret(),
        5,
        "the pause refresh keeps the caret"
    );
    assert_eq!(
        h.ui()[name_edit].selection(),
        (1, 5),
        "the pause refresh keeps the selection"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_typing_name_field_with_twenty_records_open() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-perf-typing20", 1024, 768) else {
        eprintln!("skipping perf_typing_name_field_with_twenty_records_open: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let keys: Vec<Key> = project
        .tables
        .get("items")
        .expect("items")
        .keys()
        .take(20)
        .cloned()
        .collect();
    assert_eq!(keys.len(), 20, "twenty items to open");
    for key in &keys {
        let doc = DocKey::Record {
            table: "items".to_owned(),
            key: key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        settle(&mut h);
    }
    let active = keys.last().cloned().expect("last key");
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: active,
    };
    let name_edit = match w2_editor(&h, &doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("name binding: {other:?}"),
    };
    h.focus_widget(name_edit);
    h.ui()[name_edit].select_all();
    let text = "Review Name";
    let start = Instant::now();
    h.type_text(text);
    let elapsed = start.elapsed();
    let per_char_ms = elapsed.as_secs_f64() * 1000.0 / text.chars().count() as f64;
    eprintln!("perf typing name with 20 records open: {per_char_ms:.4} ms per char");
    assert_eq!(h.ui()[name_edit].text(), text);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn r5_perf_typing_name_fields_full_project() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r5-perf-typing", 1024, 768) else {
        eprintln!("skipping r5_perf_typing_name_fields_full_project: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let item_keys: Vec<Key> = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .take(20)
        .collect();
    for key in &item_keys {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Record {
            table: "items".to_owned(),
            key: key.clone(),
        })));
    }
    settle(&mut h);
    let npc_key = m47_v1_sorted_keys(&project, "npcs")
        .first()
        .cloned()
        .expect("an NPC");
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    settle(&mut h);
    let quest_key = project.quests.keys().next().cloned().expect("a quest");
    let quest_doc = DocKey::Quest(quest_key);
    h.send(Msg::Document(DocumentMsg::Open(quest_doc.clone())));
    settle(&mut h);

    let measure =
        |h: &mut Harness<App>, edit: bevel::Handle<bevel::Edit<Msg>>, text: &str| -> f64 {
            h.focus_widget(edit);
            h.ui()[edit].select_all();
            h.paint();
            let started = Instant::now();
            h.type_text(text);
            started.elapsed().as_secs_f64() * 1000.0 / text.chars().count().max(1) as f64
        };

    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_keys[0].clone(),
    };
    h.send(Msg::Document(DocumentMsg::Activate(item_doc.clone())));
    settle(&mut h);
    let item_name = match w2_editor(&h, &item_doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("item name binding: {other:?}"),
    };
    let item_ms = measure(&mut h, item_name, "Review Item");
    eprintln!("perf typing item name field (full project, 22 tabs): {item_ms:.3} ms per char");

    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    settle(&mut h);
    let npc_name = match w2_editor(&h, &npc_doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("npc name binding: {other:?}"),
    };
    let npc_ms = measure(&mut h, npc_name, "Review Npc");
    eprintln!("perf typing NPC name field (full project, 22 tabs): {npc_ms:.3} ms per char");

    h.send(Msg::Document(DocumentMsg::Activate(quest_doc.clone())));
    settle(&mut h);
    let quest_title = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == quest_doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.title_edit)
        .expect("quest title edit");
    let quest_ms = measure(&mut h, quest_title, "Review Quest");
    eprintln!("perf typing quest title field (full project, 22 tabs): {quest_ms:.3} ms per char");

    perf_budget("typing item name (full project)", item_ms, 8.0, true);
    perf_budget("typing NPC name (full project)", npc_ms, 8.0, true);
    perf_budget("typing quest title (full project)", quest_ms, 8.0, true);
}

#[test]
fn r5_typing_record_name_keeps_title_tree_and_usages_correct() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r5-name-refresh", 1024, 768) else {
        eprintln!(
            "skipping r5_typing_record_name_keeps_title_tree_and_usages_correct: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let item_npc = npc_with_drops(&project).expect("an NPC with drops");
    let npc_target = RecordRef::new("npcs", item_npc.clone());
    let item_key = match edit::value_at_editor(
        &project,
        &npc_target,
        &FieldPath::new("drops[0].drops[0].item_id"),
    ) {
        Ok(Value::Ref(RefValue::Key(key))) => key,
        other => panic!("the NPC's first drop item: {other:?}"),
    };
    let tree = h.app().project_tree;
    if let Some(root) = h.ui()[tree].find("table:npcs") {
        h.send(Msg::Tree(TreeMsg::Expand(root)));
        h.paint();
    }
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &item_npc);
    let old_npc_name = display::record_name(&project, "npcs", &item_npc);
    let new_npc_name = "Review Harbor Keeper";
    assert_ne!(old_npc_name, new_npc_name);

    let name_edit = match w2_editor(&h, &npc_doc).fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => *widget,
        other => panic!("npc name binding: {other:?}"),
    };
    h.focus_widget(name_edit);
    h.ui()[name_edit].select_all();
    h.type_text(new_npc_name);
    settle(&mut h);

    let project = h.app().open.as_ref().unwrap().project.clone();
    assert_eq!(
        display::record_name(&project, "npcs", &item_npc),
        new_npc_name,
        "typed name is stored"
    );
    let tree = h.app().project_tree;
    let node = h.ui()[tree]
        .find(&format!("record:npcs:{}", item_npc.as_str()))
        .expect("npc tree node");
    assert_eq!(
        h.ui()[tree].caption(node),
        Some(new_npc_name),
        "tree row follows the typed name"
    );
    let panel = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == npc_doc)
        .map(|document| document.panel)
        .expect("npc panel");
    assert_eq!(
        h.ui()[panel].caption(),
        new_npc_name,
        "document tab title follows the typed name"
    );
    let captions = w2_editor(&h, &item_doc).references.captions.clone();
    assert!(
        captions
            .iter()
            .any(|caption| caption.contains(new_npc_name)),
        "the item's Referenced by list shows the new NPC name: {captions:?}"
    );
    assert!(
        !captions
            .iter()
            .any(|caption| caption.contains(&old_npc_name)),
        "the old NPC name is gone from usages: {captions:?}"
    );
}

#[test]
fn r5_typing_quest_title_updates_tree_row() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r5-quest-title-refresh", 1024, 768) else {
        eprintln!("skipping r5_typing_quest_title_updates_tree_row: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let quest_key = project.quests.keys().next().cloned().expect("a quest");
    let tree = h.app().project_tree;
    let root = h.ui()[tree].find("table:quests").expect("Quests root");
    h.send(Msg::Tree(TreeMsg::Expand(root)));
    h.paint();
    let doc = DocKey::Quest(quest_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let title_edit = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.quest.as_ref())
        .map(|quest| quest.title_edit)
        .expect("quest title edit");
    h.focus_widget(title_edit);
    h.ui()[title_edit].select_all();
    h.type_text("Review Title");
    settle(&mut h);
    let node = h.ui()[tree]
        .find(&format!("quest:{}", quest_key.as_str()))
        .expect("quest tree node");
    assert_eq!(
        h.ui()[tree].caption(node),
        Some("Review Title"),
        "quest tree row follows the typed metadata title"
    );
}

#[test]
#[ignore] // review screenshots at the two required resolutions
fn r2_records_review_screenshots() {
    for (width, height, size) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some(server) = eostudio_testdata::server() else {
            eprintln!("skipping r2_records_review_screenshots: test data is missing");
            return;
        };
        let Some(client_dir) = eostudio_testdata::client() else {
            eprintln!("skipping r2_records_review_screenshots: client test data is missing");
            return;
        };
        let temp = TempDir::new(&format!("r2-records-shots-{size}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create config");
        let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
        let drops_schema = project.schema("drops").expect("drops schema").clone();
        let drops_field = drops_schema
            .fields
            .iter()
            .find(|field| matches!(field.ty, eostudio_core::schema::FieldType::List { .. }))
            .expect("drops list field");
        let (empty_drops_npc, some_npc, hosted_shop) = {
            let npcs = project.tables.get("npcs").expect("npcs");
            let empty_drops_npc = npcs
                .iter()
                .find_map(|(key, record)| {
                    (drops_field.applies_to(record)
                        && project
                            .attached
                            .get("drops")
                            .and_then(|owners| owners.get(key))
                            .and_then(|records| records.first())
                            .and_then(|record| record.get("drops"))
                            .is_none_or(
                                |value| matches!(value, Value::List(rows) if rows.is_empty()),
                            ))
                    .then(|| key.clone())
                })
                .unwrap_or_else(|| npcs.keys().next().expect("an NPC").clone());
            let some_npc = npcs.keys().next().expect("an NPC").clone();
            let hosted_shop = npcs
                .iter()
                .find_map(|(_, record)| match record.get("behavior_id") {
                    Some(Value::Ref(RefValue::Key(key)))
                        if project
                            .tables
                            .get("shops")
                            .is_some_and(|shops| shops.contains_key(key)) =>
                    {
                        Some(key.clone())
                    }
                    _ => None,
                })
                .or_else(|| {
                    project
                        .tables
                        .get("shops")
                        .and_then(|shops| shops.keys().next().cloned())
                })
                .expect("a shop");
            (empty_drops_npc, some_npc, hosted_shop)
        };
        project.set_attached("drops", &empty_drops_npc, Vec::new());
        let items_schema = project.schema("items").expect("items schema").clone();
        for (key_name, name, item_type, level) in [
            ("r2_review_blade_a", "R2 Review Blade", "Weapon", 3),
            ("r2_review_blade_b", "R2 Review Blade", "Weapon", 7),
            ("r2_review_potion", "R2 Review Potion", "Heal", 0),
            ("r2_review_scroll", "R2 Review Scroll", "Teleport", 5),
        ] {
            let mut item = eostudio_core::project::blank_record(&items_schema);
            item.insert("name".into(), Value::Str(name.into()));
            item.insert("type".into(), Value::Enum(item_type.into()));
            item.insert("level_requirement".into(), Value::Int(level));
            project.insert_record("items", Key::new(key_name).expect("valid item key"), item);
        }
        let graphic_item = project
            .tables
            .get("items")
            .and_then(|items| {
                items
                    .iter()
                    .find_map(|(key, record)| {
                        matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value > 0)
                            .then(|| key.clone())
                    })
                    .or_else(|| items.keys().next().cloned())
            })
            .expect("an item");
        let root = project_dir.to_string_lossy().into_owned();
        project
            .save(&NativeFs, &root)
            .expect("save screenshot project");
        drop(project);
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        let deadline = Instant::now() + Duration::from_secs(60);
        while h.app().open.is_none() {
            assert!(Instant::now() < deadline, "project load timed out");
            let _ = h.wait_for_message(Duration::from_millis(100));
        }
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
        };
        settle(&mut h);

        // 1. Reference picker with a Create row for a typed missing shop name.
        let npc_doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: some_npc,
        };
        h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
        settle(&mut h);
        let project = h.app().open.as_ref().unwrap().project.clone();
        h.send(Msg::Editor(EditorMsg::Enum {
            doc: npc_doc.clone(),
            path: FieldPath::new("type"),
            row: enum_row(&project, "npcs", "NpcType", "Shop"),
        }));
        settle(&mut h);
        let field = ref_field_binding(h.app(), &npc_doc, &FieldPath::new("behavior_id"));
        h.focus_widget(field.focus);
        h.press_key(InputKey::Down, Modifiers::ALT);
        settle(&mut h);
        h.type_text("Test Bazaar");
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("r2-records-picker-create-{size}.png"));
        h.send(Msg::Ref(RefMsg::Cancelled));
        settle(&mut h);

        // 2. Drops tab of an NPC without drops.
        let drops_doc = DocKey::Record {
            table: "npcs".to_owned(),
            key: empty_drops_npc,
        };
        h.send(Msg::Document(DocumentMsg::Open(drops_doc.clone())));
        settle(&mut h);
        select_doc_tab(&mut h, &drops_doc, "Drops");
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("r2-records-drops-{size}.png"));

        // 3. Attach to NPC... open with a new name typed.
        let shop_key = {
            let project = h.app().open.as_ref().unwrap().project.clone();
            u1_find_shop_with_trades_and_crafts(&project)
                .map(|(key, _)| key)
                .unwrap_or_else(|| hosted_shop.clone())
        };
        let shop_doc = DocKey::Record {
            table: "shops".to_owned(),
            key: shop_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
        settle(&mut h);
        let attach_button = w2_editor(&h, &shop_doc)
            .references
            .attach_button
            .expect("Attach to NPC button");
        h.click_widget(attach_button);
        settle(&mut h);
        h.type_text("Review NPC");
        settle(&mut h);
        let attach_pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[attach_pick].is_open(), "attach picker is open");
        let attach_entries = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("attach entries")
            .to_vec();
        assert!(
            attach_entries
                .iter()
                .any(|entry| { entry.create_name.as_deref() == Some("Review NPC") }),
            "new name offers Create in the attach picker: {attach_entries:?}"
        );
        save_app_screenshot(&mut h, &format!("r2-records-attach-to-npc-{size}.png"));
        h.send(Msg::Ref(RefMsg::Cancelled));
        settle(&mut h);

        // 4. Bulk edit with a before/after preview.
        open_bulk(&mut h, "classes");
        h.send(Msg::Bulk(BulkMsg::ClearSelection));
        settle(&mut h);
        for row in 0..2 {
            h.send(Msg::Bulk(BulkMsg::ToggleRow { row, checked: true }));
        }
        h.send(Msg::Bulk(BulkMsg::IntOp {
            path: FieldPath::new("str"),
            op: BulkNumberOp::Add,
        }));
        h.send(Msg::Bulk(BulkMsg::IntText {
            path: FieldPath::new("str"),
            text: "5".to_owned(),
        }));
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("r2-records-bulk-preview-{size}.png"));
        close_bulk(&mut h);

        // 5. Item picker of a shop row with a filter typed: types, levels and
        // equal names show their differing details.
        h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
        settle(&mut h);
        let trades_grid = w2_editor(&h, &shop_doc)
            .grids
            .get(&FieldPath::new("trades"))
            .expect("shop trades grid")
            .grid;
        h.ui()[trades_grid].set_selected(Some((0, 0)));
        h.focus_widget(trades_grid);
        h.press_key(InputKey::F(2), Modifiers::NONE);
        settle(&mut h);
        let item_pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[item_pick].is_open(), "shop row item picker opens");
        h.type_text("R2 Review");
        settle(&mut h);
        let picker_entries = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("item picker entries")
            .to_vec();
        let duplicate_details: Vec<String> = picker_entries
            .iter()
            .filter(|entry| entry.label == "R2 Review Blade")
            .filter_map(|entry| entry.detail.clone())
            .collect();
        assert_eq!(
            duplicate_details,
            ["Level 3".to_owned(), "Level 7".to_owned()],
            "equal item names show their differing levels: {picker_entries:?}"
        );
        assert!(
            picker_entries
                .iter()
                .any(|entry| entry.label == "R2 Review Potion"
                    && entry.detail.as_deref() == Some("Heal")),
            "unique item rows show their type: {picker_entries:?}"
        );
        save_app_screenshot(&mut h, &format!("r2-records-item-picker-{size}.png"));
        h.send(Msg::Ref(RefMsg::Cancelled));
        settle(&mut h);
        // The shop itself: the item column stays compact; the long duplicate
        // detail is cut with its full text in the cell tooltip.
        save_app_screenshot(&mut h, &format!("r2-records-shop-{size}.png"));

        // 6. Graphic picker with the filter focused and Unused only available.
        let item_doc = DocKey::Record {
            table: "items".to_owned(),
            key: graphic_item,
        };
        h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
        settle(&mut h);
        h.send(Msg::Gfx(GfxMsg::OpenPicker {
            doc: item_doc,
            path: FieldPath::new("graphic_id"),
        }));
        settle(&mut h);
        w2_settle_thumbs(&mut h);
        settle(&mut h);
        save_app_screenshot(&mut h, &format!("r2-records-graphic-picker-{size}.png"));
        h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
        settle(&mut h);
    }
}
