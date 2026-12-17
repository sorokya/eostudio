use super::harness::*;

use crate::msg::{FormulaMsg, SchemaMsg, StringsMsg};

fn settle(h: &mut Harness<App>) {
    let _ = h.render();
    let _ = h.render();
}

fn open_project(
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
    settle(&mut h);
    Some((h, temp, hooks))
}

fn shot(h: &mut Harness<App>, size: &str, name: &str) {
    settle(h);
    save_app_screenshot(h, &format!("ux-records-{size}-{name}.png"));
}

fn find_attack_spell(project: &Project) -> Option<Key> {
    m47_v1_find_by_enum(project, "spells", "type", "Attack")
}

fn find_combat_npc(project: &Project) -> Option<Key> {
    m47_v1_find_by_enum(project, "npcs", "type", "Aggressive")
        .or_else(|| m47_v1_find_by_enum(project, "npcs", "type", "Passive"))
}

fn capture_editors(h: &mut Harness<App>, size: &str) {
    let project = h.app().open.as_ref().expect("project").project.clone();

    // Item editor: General and Stats.
    let item_key = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("item");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "items", &item_key);
    w2_settle_thumbs(h);
    m47_v1_select_tab(h, &doc, "General");
    w2_scroll_top(h, &doc);
    shot(h, size, "item-general");
    if m47_v1_select_tab(h, &doc, "Stats") {
        w2_scroll_top(h, &doc);
        shot(h, size, "item-stats");
    }

    // NPC editor: General, Combat, Drops, Talk.
    let npc_key = u1_find_npc_with_drops_and_talk(&project)
        .or_else(|| find_combat_npc(&project))
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned())
        .expect("npc");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "npcs", &npc_key);
    w2_settle_thumbs(h);
    for (index, caption) in ["General", "Combat", "Drops", "Talk"].iter().enumerate() {
        if m47_v1_select_tab(h, &doc, caption) || index == 0 {
            w2_scroll_top(h, &doc);
            shot(h, size, &format!("npc-{}", caption.to_lowercase()));
        }
    }
    // A combat NPC for the Combat tab if the first NPC was not fightable.
    if let Some(combat_key) = find_combat_npc(&project) {
        m47_v1_close_all_docs(h);
        let doc = m47_v1_open_record(h, "npcs", &combat_key);
        w2_settle_thumbs(h);
        if m47_v1_select_tab(h, &doc, "Combat") {
            w2_scroll_top(h, &doc);
            shot(h, size, "npc-combat");
        }
    }

    // Spell editor: General and Combat.
    let spell_key = find_attack_spell(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned())
        .expect("spell");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "spells", &spell_key);
    w2_settle_thumbs(h);
    m47_v1_select_tab(h, &doc, "General");
    w2_scroll_top(h, &doc);
    shot(h, size, "spell-general");
    if m47_v1_select_tab(h, &doc, "Combat") {
        w2_scroll_top(h, &doc);
        shot(h, size, "spell-combat");
    }

    // Class editor: General and Stat curve.
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .next()
        .expect("class");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "classes", &class_key);
    w2_settle_thumbs(h);
    w2_scroll_top(h, &doc);
    shot(h, size, "class-general");
    if m47_v1_select_tab(h, &doc, "Stat curve") {
        shot(h, size, "class-stat-curve");
    }

    // Shop editor: Trades and Crafts.
    let shop_key = u1_find_shop_with_trades_and_crafts(&project)
        .map(|(key, _)| key)
        .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
        .expect("shop");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "shops", &shop_key);
    w2_settle_thumbs(h);
    for caption in ["Trades", "Crafts"] {
        if m47_v1_select_tab(h, &doc, caption) {
            w2_scroll_top(h, &doc);
            shot(h, size, &format!("shop-{}", caption.to_lowercase()));
        }
    }

    // Inn editor.
    let inn_key = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
        .expect("inn");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "inns", &inn_key);
    w2_settle_thumbs(h);
    w2_scroll_top(h, &doc);
    shot(h, size, "inn");

    // Skill master editor.
    let (master_key, row) = u1_find_skill_master(&project)
        .or_else(|| {
            m47_v1_sorted_keys(&project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("skill master");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "skill_masters", &master_key);
    if let Some(grid) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        h.ui()[grid].select(Some((row, 0)));
    }
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: FieldPath::new("skills"),
        row,
    }));
    w2_settle_thumbs(h);
    w2_scroll_top(h, &doc);
    shot(h, size, "skill-master");

    // Formulas document.
    m47_v1_close_all_docs(h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    settle(h);
    if let Some(row) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Formulas)
        .and_then(|document| document.formula.as_ref())
        .and_then(|formula| {
            formula
                .items
                .iter()
                .position(|(field, _)| field.to_string() == "hit_rate")
        })
    {
        h.send(Msg::Formula(FormulaMsg::Select {
            doc: DocKey::Formulas,
            row,
        }));
        settle(h);
    }
    shot(h, size, "formulas");

    // Schema editor: all five tabs.
    m47_v1_close_all_docs(h);
    let schema_doc = DocKey::Schema("items".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(h);
    let spec2 = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == schema_doc)
        .and_then(|document| document.schema_doc.as_ref())
        .and_then(|state| {
            state
                .field_rows
                .iter()
                .position(|row| row.path.to_string() == "spec2")
        });
    if let Some(row) = spec2 {
        h.send(Msg::Schema(SchemaMsg::SelectField {
            doc: schema_doc.clone(),
            row,
        }));
        settle(h);
    }
    shot(h, size, "schema-fields");
    for (index, name) in [
        (1, "schema-groups"),
        (2, "schema-enums"),
        (3, "schema-layouts"),
        (4, "schema-sample"),
    ] {
        h.send(Msg::Schema(SchemaMsg::TabSelected {
            doc: schema_doc.clone(),
            index,
        }));
        shot(h, size, name);
    }

    // Graphics browser.
    m47_v1_close_all_docs(h);
    let gfx_file = if project.graphics.files.contains_key("gfx021") {
        "gfx021"
    } else {
        project
            .graphics
            .files
            .keys()
            .next()
            .map(String::as_str)
            .unwrap_or("gfx021")
    };
    let doc = m47_v1_open_gfx(h, gfx_file);
    if let Some(gfx) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.gfx.as_ref())
        && gfx.visible.len() > 4
    {
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row: 4,
        }));
    }
    w2_settle_thumbs(h);
    shot(h, size, "graphics");

    // Client strings.
    m47_v1_close_all_docs(h);
    if let Some(key) = project
        .client_files
        .keys()
        .find(|relative| relative.starts_with("strings/") && relative.ends_with(".toml"))
        .cloned()
    {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key))));
        settle(h);
        shot(h, size, "strings");
    }

    // Help pages.
    m47_v1_close_all_docs(h);
    if let Some(key) = project
        .client_files
        .keys()
        .find(|relative| relative.as_str() == "help/index.txt")
        .cloned()
    {
        h.send(Msg::Document(DocumentMsg::Open(DocKey::Text(key))));
        settle(h);
        shot(h, size, "help");
    }
}

#[test]
#[ignore = "UX records screenshot tour (writes PNGs to the scratchpad; run with --ignored)"]
fn ux_records_screenshots() {
    for (size, width, height) in [("1024", 1024, 768), ("1920", 1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("ux-records-{size}"), width, height)
        else {
            eprintln!("skipping ux_records_screenshots: test data is missing");
            return;
        };
        capture_editors(&mut h, size);
    }
}

#[test]
fn ux_records_graphic_fields_have_thumbnails_and_browser() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-records-gfx-browse", 1100, 720) else {
        eprintln!(
            "skipping ux_records_graphic_fields_have_thumbnails_and_browser: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();

    // Item graphic: thumbnail plus a browse button that opens gfx023 at the value.
    let item_key = m47_v1_find_by_enum(&project, "items", "type", "Weapon")
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    let graphic_value = match edit::value_at(
        &project,
        &RecordRef::new("items", item_key.clone()),
        &FieldPath::new("graphic_id"),
    )
    .expect("graphic id")
    {
        Value::Int(value) => u32::try_from(value).unwrap_or(0),
        other => panic!("graphic id: {other:?}"),
    };
    let editor = w2_editor(&h, &item_doc);
    let graphic = editor
        .gfx_fields
        .get(&FieldPath::new("graphic_id"))
        .expect("item graphic binding");
    assert!(graphic.visible.get(), "item graphic thumbnail is visible");
    assert!(
        graphic.image_size.get().0 > 0 && graphic.image_size.get().1 > 0,
        "item graphic shows a thumbnail"
    );
    let browse = editor.gfx_browse_buttons[&FieldPath::new("graphic_id")];
    assert!(
        h.ui()[browse].is_visible(),
        "item graphic has a browse button"
    );
    h.click_widget(browse);
    settle(&mut h);
    w2_settle_thumbs(&mut h);
    let gfx_doc = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Gfx("gfx023".to_owned()))
        .and_then(|document| document.gfx.as_ref())
        .expect("browse opens the item graphics browser");
    let selected = gfx_doc.selected.expect("an entry is selected");
    assert_eq!(
        gfx_doc.entries[selected].id, graphic_value,
        "browser selects the field's graphic"
    );

    // NPC graphic: thumbnail + browse opens gfx021 at the value.
    let npc_key = m47_v1_sorted_keys(&project, "npcs")
        .into_iter()
        .next()
        .expect("npc");
    m47_v1_close_all_docs(&mut h);
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    let npc_value = match edit::value_at(
        &project,
        &RecordRef::new("npcs", npc_key.clone()),
        &FieldPath::new("graphic_id"),
    )
    .expect("npc graphic")
    {
        Value::Int(value) => u32::try_from(value).unwrap_or(0),
        other => panic!("npc graphic: {other:?}"),
    };
    let editor = w2_editor(&h, &npc_doc);
    let graphic = editor
        .gfx_fields
        .get(&FieldPath::new("graphic_id"))
        .expect("npc graphic binding");
    assert!(graphic.visible.get());
    assert!(graphic.image_size.get().0 > 0);
    let browse = editor.gfx_browse_buttons[&FieldPath::new("graphic_id")];
    h.click_widget(browse);
    settle(&mut h);
    w2_settle_thumbs(&mut h);
    let gfx_doc = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == DocKey::Gfx("gfx021".to_owned()))
        .and_then(|document| document.gfx.as_ref())
        .expect("browse opens the NPC graphics browser");
    let selected = gfx_doc.selected.expect("an entry is selected");
    assert_eq!(gfx_doc.entries[selected].id, npc_value);

    // Spell icon and effect graphic both have thumbnails and browse buttons.
    let spell_key = find_attack_spell(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").first().cloned())
        .expect("spell");
    m47_v1_close_all_docs(&mut h);
    let spell_doc = m47_v1_open_record(&mut h, "spells", &spell_key);
    m47_v1_select_tab(&mut h, &spell_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &spell_doc);
    let editor = w2_editor(&h, &spell_doc);
    for (field, file) in [("icon_id", "gfx025"), ("graphic_id", "gfx024")] {
        let path = FieldPath::new(field);
        let graphic = editor
            .gfx_fields
            .get(&path)
            .unwrap_or_else(|| panic!("{field} has a graphic binding"));
        assert!(graphic.visible.get(), "{field} thumbnail is visible");
        assert!(graphic.image_size.get().0 > 0, "{field} shows a thumbnail");
        let browse = editor.gfx_browse_buttons[&path];
        assert!(h.ui()[browse].is_visible(), "{field} has a browse button");
        let value = match edit::value_at(
            &project,
            &RecordRef::new("spells", spell_key.clone()),
            &path,
        )
        .expect("spell graphic value")
        {
            Value::Int(value) => u32::try_from(value).unwrap_or(0),
            other => panic!("spell graphic: {other:?}"),
        };
        h.send(Msg::Document(DocumentMsg::Activate(spell_doc.clone())));
        settle(&mut h);
        h.click_widget(browse);
        settle(&mut h);
        w2_settle_thumbs(&mut h);
        let gfx_doc = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::Gfx(file.to_owned()))
            .and_then(|document| document.gfx.as_ref())
            .unwrap_or_else(|| panic!("browse opens {file}"));
        let selected = gfx_doc.selected.expect("an entry is selected");
        assert_eq!(
            gfx_doc.entries[selected].id, value,
            "{field} selected in {file}"
        );
    }
}

#[test]
fn ux_records_coordinate_ranges_follow_target_map() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-records-coord-ranges", 1100, 720) else {
        eprintln!("skipping ux_records_coordinate_ranges_follow_target_map: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let inn_key = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
        .expect("inn");
    let doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &doc);
    let record = project
        .tables
        .get("inns")
        .and_then(|inns| inns.get(&inn_key))
        .cloned()
        .expect("inn record");
    let map_schema = project.map_schema().expect("map schema");
    let dims = |value: Option<&Value>| -> Option<(i32, i32)> {
        let key = match value {
            Some(Value::Ref(RefValue::Key(key))) => key.clone(),
            Some(Value::Int(id)) if *id > 0 => project
                .lock
                .table("maps")
                .and_then(|lock| lock.key_of(*id as u32))
                .cloned()?,
            _ => return None,
        };
        let map = project.map_documents.get(&key)?;
        Some((
            map_model::map_width(map, map_schema),
            map_model::map_height(map, map_schema),
        ))
    };
    let check_axis = |h: &mut Harness<App>, field: &str, expected: Option<i64>| {
        let editor = w2_editor(h, &doc);
        let range = editor
            .range_label(&FieldPath::new(field))
            .unwrap_or_else(|| panic!("{field} range label"));
        let caption = h.ui()[range].caption().to_owned();
        if let Some(max) = expected {
            assert_eq!(
                caption,
                format!("0\u{2013}{max}"),
                "{field} range follows its map"
            );
        }
    };
    let spawn_dims = dims(record.get("spawn_map"));
    check_axis(&mut h, "spawn_x", spawn_dims.map(|(w, _)| i64::from(w - 1)));
    check_axis(&mut h, "spawn_y", spawn_dims.map(|(_, h)| i64::from(h - 1)));
    let sleep_dims = dims(record.get("sleep_map"));
    check_axis(&mut h, "sleep_x", sleep_dims.map(|(w, _)| i64::from(w - 1)));
    check_axis(&mut h, "sleep_y", sleep_dims.map(|(_, h)| i64::from(h - 1)));
    // No map chosen falls back to the field's game range.
    check_axis(&mut h, "alternate_spawn_x", Some(249));

    // Changing the chosen map updates the axis ranges live.
    if let Some(current) = spawn_dims {
        let other = project
            .map_documents
            .iter()
            .find(|(_key, map)| {
                let width = map_model::map_width(map, map_schema);
                let height = map_model::map_height(map, map_schema);
                width > 0 && height > 0 && (width, height) != current
            })
            .map(|(key, map)| {
                (
                    key.clone(),
                    map_model::map_width(map, map_schema),
                    map_model::map_height(map, map_schema),
                )
            });
        if let Some((other_key, width, height)) = other {
            let old = record
                .get("spawn_map")
                .cloned()
                .unwrap_or(Value::Ref(RefValue::None));
            h.send(Msg::Command(CommandMsg::Apply {
                doc: doc.clone(),
                command: edit::Command::SetValue {
                    target: RecordRef::new("inns", inn_key.clone()),
                    path: FieldPath::new("spawn_map"),
                    old,
                    new: Value::Ref(RefValue::Key(other_key)),
                },
                coalesce: false,
            }));
            settle(&mut h);
            check_axis(&mut h, "spawn_x", Some(i64::from(width - 1)));
            check_axis(&mut h, "spawn_y", Some(i64::from(height - 1)));
        }
    }
}

#[test]
fn ux_records_strings_toolbar_follows_selection() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-records-strings-toolbar", 1100, 720) else {
        eprintln!("skipping ux_records_strings_toolbar_follows_selection: test data is missing");
        return;
    };
    let doc = DocKey::Text("strings/dat001.toml".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let handles = |h: &Harness<App>| {
        let strings = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.strings.as_ref())
            .expect("strings doc");
        (
            strings.selected,
            strings.add_button,
            strings.insert_button,
            strings.remove_button,
            strings.up_button,
            strings.down_button,
            strings.edf.lines.len(),
        )
    };
    let (selected, add, insert, remove, up, down, lines) = handles(&h);
    assert_eq!(selected, Some(0), "first line selected on open");
    assert!(h.ui()[add].is_enabled());
    assert!(h.ui()[insert].is_enabled());
    assert!(h.ui()[remove].is_enabled());
    assert!(!h.ui()[up].is_enabled(), "Up is disabled on the first line");
    assert!(
        h.ui()[down].is_enabled(),
        "Down is enabled on the first line"
    );

    h.send(Msg::Strings(StringsMsg::SelectLine {
        doc: doc.clone(),
        row: lines - 1,
    }));
    settle(&mut h);
    let (selected, _, _, remove, up, down, _) = handles(&h);
    assert_eq!(selected, Some(lines - 1));
    assert!(h.ui()[remove].is_enabled());
    assert!(h.ui()[up].is_enabled());
    assert!(
        !h.ui()[down].is_enabled(),
        "Down is disabled on the last line"
    );

    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: "no-such-line-anywhere".to_owned(),
    }));
    settle(&mut h);
    let (selected, add, insert, remove, up, down, _) = handles(&h);
    assert_eq!(selected, None);
    assert!(
        h.ui()[add].is_enabled(),
        "Add stays available with no matches"
    );
    assert!(!h.ui()[insert].is_enabled());
    assert!(!h.ui()[remove].is_enabled());
    assert!(!h.ui()[up].is_enabled());
    assert!(!h.ui()[down].is_enabled());
    assert_eq!(
        h.ui()[add].hint_text(),
        "Add a blank line at the end of the table"
    );

    h.send(Msg::Strings(StringsMsg::Filter {
        doc: doc.clone(),
        text: String::new(),
    }));
    settle(&mut h);
    let (selected, _, _, remove, _, down, _) = handles(&h);
    assert_eq!(selected, Some(0));
    assert!(h.ui()[remove].is_enabled());
    assert!(h.ui()[down].is_enabled());
}

#[test]
fn ux_records_shop_has_no_empty_general_tab_and_formulas_fit() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-records-layout", 1024, 768) else {
        eprintln!(
            "skipping ux_records_shop_has_no_empty_general_tab_and_formulas_fit: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let shop_key = u1_find_shop_with_trades_and_crafts(&project)
        .map(|(key, _)| key)
        .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
        .expect("shop");
    let shop_doc = m47_v1_open_record(&mut h, "shops", &shop_key);
    let editor = w2_editor(&h, &shop_doc);
    assert_eq!(
        editor.tab_captions(),
        vec!["Trades".to_owned(), "Crafts".to_owned()],
        "shop requirements live in the Record header instead of an empty General tab"
    );
    for field in ["name", "min_level", "max_level", "class_requirement"] {
        assert!(
            editor.field_meta.contains_key(&FieldPath::new(field)),
            "shop {field} is present in the Record header"
        );
    }
    let header_count = ["name", "min_level", "max_level", "class_requirement"]
        .iter()
        .filter(|field| editor.field_meta.contains_key(&FieldPath::new(**field)))
        .count();
    assert_eq!(header_count, 4);

    m47_v1_close_all_docs(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(DocKey::Formulas)));
    settle(&mut h);
    let (scroll, group, grid) = {
        let formula = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == DocKey::Formulas)
            .and_then(|document| document.formula.as_ref())
            .expect("formulas doc");
        (
            formula.scroll,
            formula.formula_group,
            formula.variables_grid,
        )
    };
    let scroll_rect = h.widget_rect(scroll).expect("formula scroll");
    let group_rect = h.widget_rect(group).expect("formula group");
    assert!(
        group_rect.right() <= scroll_rect.right() + 2
            && group_rect.bottom() <= scroll_rect.bottom() + 2,
        "formula group fits the 1024x768 pane: {group_rect:?} in {scroll_rect:?}"
    );
    let grid_rect = h.widget_rect(grid).expect("variables grid");
    let columns: i32 = h.ui()[grid]
        .columns()
        .iter()
        .map(|column| column.get_width())
        .sum();
    assert!(
        columns <= grid_rect.width,
        "variables columns fit without a horizontal scroll bar: {columns} in {}",
        grid_rect.width
    );
}
