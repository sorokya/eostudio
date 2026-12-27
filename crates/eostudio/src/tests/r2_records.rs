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
