//! r2-records: finish a record without leaving it.

use super::harness::*;

use crate::display;
use bevel::PickList;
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
    h.ui().set_form_size(form, width, height);
    let _ = h.render();
    let _ = h.render();
    Some((h, temp, hooks))
}

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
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
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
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
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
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
    h.ui()[drops_grid].select(Some((0, 0)));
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

    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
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
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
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
    h.ui().set_form_size(form, 1024, 768);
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
        tabs.iter().any(|tab| tab == "Drops"),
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
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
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
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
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
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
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
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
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
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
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
fn r2_records_returning_to_a_tab_restores_field_cell_caret_and_scroll() {
    let Some((mut h, _temp, _hooks)) = open_r2_project("r2-records-return", 1024, 768) else {
        eprintln!(
            "skipping r2_records_returning_to_a_tab_restores_field_cell_caret_and_scroll: test data is missing"
        );
        return;
    };
    let form = h.app().form;
    h.ui().set_form_size(form, 1024, 600);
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
    h.ui()[general_scroll].scroll_to(Point::new(0, 80));
    settle(&mut h);
    let saved_scroll = h.ui()[general_scroll].position();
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
        h.ui()[general_scroll].position(),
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
    assert_eq!(h.ui()[general_scroll].position(), saved_scroll);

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
        h.ui()[grid].select(Some((rows - 1, 1)));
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
