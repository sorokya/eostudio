use super::harness::*;

#[test]
fn ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping ref_field_keyboard_pick_follow_undo_redo_save_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("ref-field");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let before = tree_contents(&project_dir);
    let item_key = item_for_ref_test(&initial_project);
    let target = RecordRef::new("items", item_key.clone());
    let ref_path = FieldPath::new("class_requirement");
    let old_value = edit::value_at(&initial_project, &target, &ref_path).unwrap();
    let (class_key, class_name, class_row) = unique_class_target(&initial_project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let form = h.app().form;
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    let (ref_field, scroll, name_edit) = {
        let app = h.app();
        let document = app
            .documents
            .iter()
            .find(|d| d.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let name_edit = match editor.fields.get(&FieldPath::new("name")) {
            Some(FieldBinding::Str { widget }) => *widget,
            other => panic!("item name binding: {other:?}"),
        };
        (
            ref_field_binding(app, &doc, &ref_path),
            editor.tab_scroll("General").unwrap_or(editor.scroll),
            name_edit,
        )
    };

    // Tab reaches the ref field from the previous form control in the General tab.
    scroll_field_into_view(&mut h, scroll, ref_field.focus);
    h.focus_widget(name_edit);
    let mut tabs = 0;
    while !h.has_focus(ref_field.focus) && tabs < 200 {
        h.press_key(BevelKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(ref_field.focus),
        "Tab should reach the ref field (stopped after {tabs} tabs)"
    );

    // Typing a printable character opens the picker pre-filtered with it.
    h.press_key(InputKey::Char('x'), Modifiers::NONE);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "typing opens the picker");
    assert_eq!(h.ui()[pick].filter(), "x");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // Alt+Down opens the picker; typing part of the target name filters it.
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[pick].is_open(), "Alt+Down opens the picker");
    assert_eq!(h.ui()[pick].filter(), "");
    if let Value::Ref(RefValue::Key(current)) = &old_value {
        let classes = class_names_by_id(&initial_project);
        if let Some(index) = classes.iter().position(|(key, _)| key == current) {
            assert_eq!(
                h.ui()[pick].selected(),
                Some(index + 1),
                "the picker pre-selects the current value"
            );
        }
    }
    assert!(
        h.ui()[pick].len() == class_names_by_id(&initial_project).len() + 1,
        "the picker lists (none) plus every class"
    );
    h.type_text(&class_name.to_lowercase());
    assert_eq!(h.ui()[pick].filter(), class_name.to_lowercase());
    let row_count = h.ui()[pick].len();
    assert!(row_count > class_row);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::Key(class_key.clone()))
    );
    assert!(
        h.has_focus(ref_field.link),
        "focus returns to the ref field's link after picking"
    );

    // Reopening pre-selects the newly picked record; snapshot the form and open picker.
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[pick].is_open());
    assert_eq!(
        h.ui()[pick].selected(),
        Some(class_row),
        "the reopened picker pre-selects the picked record"
    );
    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/a5-field.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save the ref field snapshot");
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // Enter on the link follows the reference and opens the target document.
    h.focus_widget(ref_field.link);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let target_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == target_doc),
        "following the reference opens the target document"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(target_doc.panel_id().as_str())
    );

    // Return to the item document and undo/redo/save from the ref field's focus.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc.panel_id().as_str())
    );
    h.focus_widget(ref_field.link);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        old_value
    );
    h.press_key(InputKey::Char('y'), Modifiers::CTRL);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::Key(class_key))
    );
    h.press_key(InputKey::Char('s'), Modifiers::CTRL);
    assert!(!h.app().open.as_ref().unwrap().project.is_dirty());
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
    let caption = h.ui().form_caption(form).expect("caption").to_owned();
    assert!(
        !caption.ends_with(" *"),
        "clean caption after save: {caption}"
    );

    let after = tree_contents(&project_dir);
    let mut paths: Vec<&String> = before.keys().chain(after.keys()).collect();
    paths.sort();
    paths.dedup();
    let changed: Vec<String> = paths
        .into_iter()
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect();
    assert_eq!(
        changed,
        vec![format!("items/{item_key}.toml")],
        "saving changes only the edited item's TOML"
    );
}

#[test]
fn ref_field_broken_reference_quick_fixes_clear_and_undo_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping ref_field_broken_reference_quick_fixes_clear_and_undo_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping ref_field_broken_reference_quick_fixes_clear_and_undo_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("ref-broken");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&project);
    let target = RecordRef::new("items", item_key.clone());
    let ref_path = FieldPath::new("class_requirement");
    let missing = Key::new("missing_class").expect("key");
    let mut record = project
        .tables
        .get("items")
        .and_then(|records| records.get(&item_key))
        .expect("item record")
        .clone();
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Key(missing.clone())),
    );
    project.insert_record("items", item_key.clone(), record);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save broken project");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let dock = h.app().dock;
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    let ref_field = ref_field_binding(h.app(), &doc, &ref_path);
    let scroll = doc_tab_scroll(&h, &doc, "General");
    scroll_field_into_view(&mut h, scroll, ref_field.focus);

    assert!(
        h.ui()[ref_field.broken].is_visible(),
        "broken text is shown"
    );
    assert!(
        h.ui()[ref_field.pick_fix].is_visible(),
        "pick quick fix is shown"
    );
    assert!(
        h.ui()[ref_field.clear_fix].is_visible(),
        "clear quick fix is shown"
    );
    assert!(
        !h.ui()[ref_field.link].is_visible(),
        "no link for a broken ref"
    );
    assert_eq!(ref_field.current_table().as_deref(), Some("classes"));

    let snapshot = Path::new("/tmp/claude-1000/s/063824200243/scratchpad/a5-broken.png");
    if let Some(parent) = snapshot.parent() {
        fs::create_dir_all(parent).expect("create snapshot directory");
    }
    h.render()
        .save_png(snapshot)
        .expect("save the broken reference snapshot");

    // "pick a record" opens the target table's picker.
    h.click_widget(ref_field.pick_fix);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "pick quick fix opens the picker");
    assert_eq!(
        h.ui()[pick].len(),
        class_names_by_id(&h.app().open.as_ref().unwrap().project).len() + 1
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    assert!(!h.ui()[pick].is_open());

    // "clear" sets none, is undoable, and restores the broken state.
    h.click_widget(ref_field.clear_fix);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::None)
    );
    assert!(!h.ui()[ref_field.broken].is_visible());
    assert!(h.ui()[ref_field.none].is_visible());
    assert_eq!(h.ui()[ref_field.none].caption(), "(none)");
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(true));
    h.focus_widget(ref_field.focus);
    h.press_key(InputKey::Char('z'), Modifiers::CTRL);
    assert_eq!(
        edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
        Value::Ref(RefValue::Key(missing))
    );
    assert!(h.ui()[ref_field.broken].is_visible());
    assert!(h.ui()[ref_field.pick_fix].is_visible());
    assert!(h.ui()[ref_field.clear_fix].is_visible());
    assert_eq!(h.ui()[dock].is_panel_dirty(&doc.panel_id()), Some(false));
}

#[test]
fn ref_field_polymorphic_switches_tables_with_discriminator() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping ref_field_polymorphic_switches_tables_with_discriminator: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping ref_field_polymorphic_switches_tables_with_discriminator: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("ref-poly");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let npc_key = initial_project
        .tables
        .get("npcs")
        .and_then(|records| records.keys().next())
        .expect("an NPC record")
        .clone();
    let doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    let target = RecordRef::new("npcs", npc_key);
    let type_path = FieldPath::new("type");
    let ref_path = FieldPath::new("behavior_id");
    let variants: Vec<String> = initial_project
        .schema("npcs")
        .and_then(|schema| schema.enum_def("NpcType"))
        .map(|definition| definition.values.keys().cloned().collect())
        .unwrap_or_default();
    let row_of = |name: &str| {
        variants
            .iter()
            .position(|variant| variant == name)
            .unwrap_or_else(|| panic!("NpcType has {name}"))
    };
    let shops = records_by_id(&initial_project, "shops");
    let inns = records_by_id(&initial_project, "inns");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    select_doc_tab(&mut h, &doc, "General");
    let scroll = doc_tab_scroll(&h, &doc, "General");

    // Shop discriminator selects the shops table.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: type_path.clone(),
        row: row_of("Shop"),
    }));
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert_eq!(field.current_table().as_deref(), Some("shops"));
    scroll_field_into_view(&mut h, scroll, field.focus);
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open());
    assert_eq!(h.ui()[pick].len(), shops.len() + 1);
    if let Some((shop_key, _)) = shops.first() {
        // Home selects "(none)"; Down selects the first shop row.
        h.press_key(InputKey::Home, Modifiers::NONE);
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        assert_eq!(
            edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
            Value::Ref(RefValue::Key(shop_key.clone()))
        );
        let field = ref_field_binding(h.app(), &doc, &ref_path);
        assert_eq!(field.current_table().as_deref(), Some("shops"));
        assert!(h.ui()[field.link].is_visible());
    } else {
        h.press_key(InputKey::Escape, Modifiers::NONE);
    }

    // Inn discriminator switches to the inns table.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: type_path.clone(),
        row: row_of("Inn"),
    }));
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert_eq!(field.current_table().as_deref(), Some("inns"));
    h.focus_widget(field.focus);
    h.press_key(InputKey::Down, Modifiers::ALT);
    assert!(h.ui()[pick].is_open());
    assert_eq!(h.ui()[pick].len(), inns.len() + 1);
    if let Some((inn_key, _)) = inns.first() {
        h.press_key(InputKey::Home, Modifiers::NONE);
        h.press_key(InputKey::Down, Modifiers::NONE);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        assert_eq!(
            edit::value_at(&h.app().open.as_ref().unwrap().project, &target, &ref_path).unwrap(),
            Value::Ref(RefValue::Key(inn_key.clone()))
        );
        assert_eq!(
            ref_field_binding(h.app(), &doc, &ref_path)
                .current_table()
                .as_deref(),
            Some("inns")
        );
    } else {
        h.press_key(InputKey::Escape, Modifiers::NONE);
    }

    // An unmapped discriminator disables the field with a short reason.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: doc.clone(),
        path: type_path,
        row: row_of("Friendly"),
    }));
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert_eq!(field.current_table(), None);
    assert!(!h.ui()[field.focus].is_visible());
    assert!(!h.ui()[field.link].is_visible());
    assert!(h.ui()[field.none].is_visible());
    assert!(!h.ui()[field.none].is_enabled());
    let reason = h.ui()[field.none].caption().to_owned();
    assert!(
        reason.contains("Friendly"),
        "disabled reason names the discriminator: {reason}"
    );
    assert!(!h.ui()[field.drop].is_enabled());
}

#[test]
fn record_editor_tab_scrolls_focused_field_into_view() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping record_editor_tab_scrolls_focused_field_into_view: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping record_editor_tab_scrolls_focused_field_into_view: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("scroll-focus");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (npc_key, _npc_name, npc_filter) = npc_with_drops_and_goto_filter(&project)
        .expect("a test NPC with drops and a unique Go to name filter");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    // 900x700 leaves the stacked Combat sections scrolled past the viewport,
    // so focusing the last field exercises reveal-on-focus after the compact
    // header/help strip (M4.7 W2).
    let mut h = Harness::<App>::new(900, 700).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    // Open the NPC using only the keyboard.
    h.press_key(InputKey::Char(','), Modifiers::CTRL);
    h.type_text(&npc_filter);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key,
    };
    let (drops_grid, experience_spin) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.open && document.key == npc_doc)
            .expect("NPC document open");
        let editor = document.editor.as_ref().expect("record editor");
        let drops = editor
            .grids
            .get(&FieldPath::new("drops[0].drops"))
            .expect("drops grid")
            .grid;
        let FieldBinding::IntSpin { widget } = editor
            .fields
            .get(&FieldPath::new("experience"))
            .expect("experience binding")
        else {
            panic!("experience is a spin edit");
        };
        (drops, *widget)
    };

    // The Drops tab's grid is reachable by keyboard in the active tab.
    select_doc_tab(&mut h, &npc_doc, "Drops");
    let drops_scroll = doc_tab_scroll(&h, &npc_doc, "Drops");
    let mut tabs = 0;
    while !h.has_focus(drops_grid) && tabs < 100 {
        h.press_key(InputKey::Tab, Modifiers::NONE);
        tabs += 1;
    }
    assert!(
        h.has_focus(drops_grid),
        "Tab should reach the drops grid (stopped after {tabs} tabs)"
    );
    {
        let scroll_rect = h.widget_rect(drops_scroll).expect("scroll box visible");
        let grid_rect = h.widget_rect(drops_grid).expect("drops grid visible");
        assert!(
            grid_rect.y >= scroll_rect.y && grid_rect.bottom() <= scroll_rect.bottom(),
            "the focused grid is inside the viewport: {grid_rect:?} in {scroll_rect:?}"
        );
    }

    // Combat is a long tab: focusing its last field scrolls that tab's scroll box.
    select_doc_tab(&mut h, &npc_doc, "Combat");
    let combat_scroll = doc_tab_scroll(&h, &npc_doc, "Combat");
    h.render();
    h.focus_widget(experience_spin);
    assert!(h.has_focus(experience_spin), "experience takes focus");
    assert!(
        h.ui()[combat_scroll].position().y > 0,
        "focusing an off-screen field scrolled the tab"
    );
    let field_rect = h.widget_rect(experience_spin).expect("last field visible");
    let scroll_rect = h.widget_rect(combat_scroll).expect("scroll box visible");
    assert!(
        field_rect.y >= scroll_rect.y && field_rect.bottom() <= scroll_rect.bottom(),
        "the focused field is inside the viewport: {field_rect:?} in {scroll_rect:?}"
    );
}

#[test]
fn record_help_updates_on_tab_without_timer_advance() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping record_help_updates_on_tab_without_timer_advance: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping record_help_updates_on_tab_without_timer_advance: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("help-tab");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = item_for_ref_test(&initial_project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let _ = h.render();
    select_doc_tab(&mut h, &doc, "General");
    let (subtype_widget, special_widget) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("item document");
        let editor = document.editor.as_ref().expect("record editor");
        let widget = |path: &str| match editor.fields.get(&FieldPath::new(path)) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("{path} enum binding: {other:?}"),
        };
        (widget("subtype"), widget("special"))
    };
    let (initial_title, initial_body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(initial_title, "");
    assert!(
        initial_body.contains("Items: equipment, consumables and special items."),
        "tab description before Tab: {initial_body}"
    );

    // Only Tab moves the focus; no timer is run.
    focus_with_tab(&mut h, subtype_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Subtype");
    assert!(body.contains("Extra item class"), "subtype help: {body}");

    focus_with_tab(&mut h, special_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Special");
    assert!(
        body.contains("rarity") || body.contains("special"),
        "special help: {body}"
    );
}

#[test]
fn broken_reference_form_and_grid_use_error_text_and_snapshot() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!(
            "skipping broken_reference_form_and_grid_use_error_text_and_snapshot: test data is missing"
        );
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!(
            "skipping broken_reference_form_and_grid_use_error_text_and_snapshot: client test data is missing"
        );
        return;
    };
    let temp = TempDir::new("a8-broken");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (shop_key, mut record) = project
        .tables
        .get("shops")
        .and_then(|shops| shops.iter().next())
        .map(|(key, record)| (key.clone(), record.clone()))
        .expect("the imported project has a shop");
    record.insert(
        "class_requirement".to_owned(),
        Value::Ref(RefValue::Dangling(251)),
    );
    let missing_item = Key::new("missing_trade_item").expect("key");
    let mut trade = Record::new();
    trade.insert(
        "item_id".to_owned(),
        Value::Ref(RefValue::Key(missing_item)),
    );
    trade.insert("buy_price".to_owned(), Value::Int(10));
    trade.insert("sell_price".to_owned(), Value::Int(5));
    trade.insert("max_amount".to_owned(), Value::Int(1));
    record.insert("trades".to_owned(), Value::List(vec![Value::Struct(trade)]));
    project.insert_record("shops", shop_key.clone(), record);
    let root = project_dir.to_string_lossy().into_owned();
    project.save(&NativeFs, &root).expect("save broken shop");
    drop(project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key,
    };
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let ref_path = FieldPath::new("class_requirement");
    let field = ref_field_binding(h.app(), &doc, &ref_path);
    assert!(
        h.ui()[field.broken].is_visible(),
        "the broken reference label is shown in the form"
    );
    assert_eq!(h.ui()[field.broken].caption(), "dangling id 251");
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("trades")))
        .map(|binding| binding.grid)
        .expect("trades grid");
    assert_eq!(h.ui()[grid].cell(0, 0), "missing: missing_trade_item");
    assert_eq!(
        h.ui()[grid].cell_color(0, 0),
        Some(TextColor::Role(ColorRole::ErrorText)),
        "missing grid reference cell is drawn in ErrorText"
    );
    assert_eq!(h.ui()[grid].cell_color(0, 1), None);

    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a8-broken.png"))
        .expect("save broken reference snapshot");
}

// ---------------------------------------------------------------------------
// M4.7 W4: ref links without raw ids, deterministic bitmap test
// ---------------------------------------------------------------------------

#[test]
fn m47_w4_ref_links_show_names_only_and_id_in_tooltip() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w4_ref_links: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w4_ref_links: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w4-refs");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let inn_key = u1_find_inn_with_map(&initial_project).expect("an inn with a spawn map");
    let (master_key, master_row) = u1_find_skill_master(&initial_project)
        .or_else(|| {
            m47_v1_sorted_keys(&initial_project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("a skill master");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
        let _ = h.render();
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();

    // Inn spawn map ref link: icon + map name only, no "#id" suffix; the raw
    // id is in the link tooltip and the legacy id label stays hidden.
    let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    let spawn_ref = ref_field_binding(h.app(), &inn_doc, &FieldPath::new("spawn_map"));
    let spawn_map = match project
        .tables
        .get("inns")
        .and_then(|inns| inns.get(&inn_key))
        .and_then(|record| record.get("spawn_map"))
    {
        Some(Value::Ref(RefValue::Key(key))) => key.clone(),
        other => panic!("inn spawn_map ref: {other:?}"),
    };
    let map_name = project
        .map_documents
        .get(&spawn_map)
        .and_then(|map| {
            let schema = project.map_schema()?;
            Some(map_display_name(&spawn_map, map, schema))
        })
        .unwrap_or_else(|| spawn_map.as_str().to_owned());
    let map_id = project
        .lock
        .table("maps")
        .and_then(|lock| lock.id_of(&spawn_map))
        .expect("spawn map has a locked id");
    assert!(
        h.ui()[spawn_ref.link].is_visible(),
        "spawn map link visible"
    );
    assert_eq!(h.ui()[spawn_ref.link].caption(), map_name);
    assert!(
        !h.ui()[spawn_ref.link].caption().contains('#'),
        "ref link caption has no raw id: {:?}",
        h.ui()[spawn_ref.link].caption()
    );
    assert!(
        !h.ui()[spawn_ref.id].is_visible(),
        "the dimmed raw id label is hidden"
    );
    let hint = h.ui()[spawn_ref.link].hint_text().to_owned();
    assert!(
        hint.contains(&format!("#{map_id}")),
        "link tooltip carries the raw id #{map_id}: {hint:?}"
    );
    let link_rect = h.widget_rect(spawn_ref.link).expect("link rect");
    let caption_width = h.ui().text_size(map_name.as_str(), false).width;
    assert!(
        link_rect.width >= 16 + 4 + caption_width,
        "link has room for icon, gap and caption without overlap: {link_rect:?}, caption {caption_width}px"
    );

    // Skill master: the spell lives in the skills table, not the detail pane.
    drop(inn_doc);
    h.send(Msg::Document(DocumentMsg::CloseAll));
    let _ = h.render();
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    let _ = h.render();
    let _ = h.render();
    let skill_path = FieldPath::new(format!("skills[{master_row}].skill_id"));
    let master_editor = w2_editor(&h, &master_doc);
    assert!(
        !master_editor.fields.contains_key(&skill_path),
        "skill master detail pane has no spell ref"
    );
    let skills_grid = master_editor
        .grids
        .get(&FieldPath::new("skills"))
        .map(|grid| grid.grid)
        .expect("skills grid");
    let skill_cell = h.ui()[skills_grid].cell(master_row, 0).to_owned();
    assert!(
        !skill_cell.is_empty() && !skill_cell.contains('#'),
        "skills table spell cell shows the name only: {skill_cell:?}"
    );

    // All visible ref links in both editors keep names free of '#'.
    for (doc, label) in [(&master_doc, "skill master")] {
        let editor = w2_editor(&h, doc);
        for (path, binding) in &editor.fields {
            if let FieldBinding::Ref { field } = binding
                && h.ui()[field.link].is_visible()
            {
                assert!(
                    !h.ui()[field.link].caption().contains('#'),
                    "{label} ref {} caption has raw id: {:?}",
                    path.as_str(),
                    h.ui()[field.link].caption()
                );
                assert!(!h.ui()[field.id].is_visible());
            }
        }
    }
}
