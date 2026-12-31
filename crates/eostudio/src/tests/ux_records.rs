use super::harness::*;

use crate::msg::{FormulaMsg, SchemaMsg, StringsMsg};

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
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
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
    };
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

    // Class editor: General and Stat Curve.
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .next()
        .expect("class");
    m47_v1_close_all_docs(h);
    let doc = m47_v1_open_record(h, "classes", &class_key);
    w2_settle_thumbs(h);
    w2_scroll_top(h, &doc);
    shot(h, size, "class-general");
    if m47_v1_select_tab(h, &doc, "Stat Curve") {
        shot(h, size, "class-stat-curve");
    }

    // Shop editor: one untabbed page with Trades and Crafts.
    let shop_key = u1_find_shop_with_trades_and_crafts(&project)
        .map(|(key, _)| key)
        .or_else(|| m47_v1_sorted_keys(&project, "shops").first().cloned())
        .expect("shop");
    m47_v1_close_all_docs(h);
    let _doc = m47_v1_open_record(h, "shops", &shop_key);
    w2_settle_thumbs(h);
    w2_scroll_top(h, &_doc);
    shot(h, size, "shop");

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
        h.ui()[grid].set_selected(Some((row, 0)));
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
#[ignore = "UX records screenshot tour (writes PNGs to target/review; run with --ignored)"]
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
    check_axis(&mut h, "spawn_x", spawn_dims.map(|(w, _)| i64::from(w)));
    check_axis(&mut h, "spawn_y", spawn_dims.map(|(_, h)| i64::from(h)));
    let sleep_dims = dims(record.get("sleep_map"));
    check_axis(&mut h, "sleep_x", sleep_dims.map(|(w, _)| i64::from(w)));
    check_axis(&mut h, "sleep_y", sleep_dims.map(|(_, h)| i64::from(h)));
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
            check_axis(&mut h, "spawn_x", Some(i64::from(width)));
            check_axis(&mut h, "spawn_y", Some(i64::from(height)));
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
        h.ui()[add].hint(),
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
    assert!(
        editor.tab_captions().is_empty(),
        "shop editor is one untabbed panel with requirements in the Record header"
    );
    for path in ["trades", "crafts"] {
        assert!(
            editor.grids.contains_key(&FieldPath::new(path)),
            "shop {path} grid is on the single panel"
        );
    }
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
        .map(|column| column.width())
        .sum();
    assert!(
        columns <= grid_rect.width,
        "variables columns fit without a horizontal scroll bar: {columns} in {}",
        grid_rect.width
    );
}

// ---------------------------------------------------------------------------
// ux-fix1: record, graphics and map preview sweep
// ---------------------------------------------------------------------------

fn ux_fix1_rasterise(
    scene: &eostudio_render::Scene,
    source: &crate::bitmap_source::AppBitmapSource,
    width: u32,
    height: u32,
    camera: eostudio_render::Camera,
) -> eostudio_render::Rgba8 {
    eostudio_render::rasterise(scene, source, width, height, camera)
}

fn ux_fix1_diff_pixels(full: &eostudio_render::Rgba8, base: &eostudio_render::Rgba8) -> usize {
    full.pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(base.pixels.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count()
}

fn ux_fix1_graphic_of(project: &Project, table: &str, record: &Record, gfx_file: &str) -> i64 {
    let Some(schema) = project.schema(table) else {
        return 0;
    };
    schema
        .fields
        .iter()
        .find(|field| {
            field
                .roles
                .iter()
                .any(|role| matches!(role, Role::Graphic(Some(file)) if file == gfx_file))
        })
        .and_then(|field| match record.get(&field.name) {
            Some(Value::Int(value)) => Some(*value),
            _ => None,
        })
        .unwrap_or(0)
}

fn ux_fix1_finish(failures: &[String], what: &str) {
    if failures.is_empty() {
        return;
    }
    panic!(
        "{what} preview sweep found {} failure(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(25)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn fb5_all_record_preview_graphics_fit_their_viewports() {
    let Some((h, _temp, _hooks)) = open_project("fb5-preview-fit", 1100, 720) else {
        eprintln!(
            "skipping fb5_all_record_preview_graphics_fit_their_viewports: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let ground = crate::iso_stage::ground_tile(&project, &source);
    let mut failures = Vec::new();
    let check = |what: String,
                 frame: &crate::editor::preview::PreviewFrame,
                 failures: &mut Vec<String>| {
        if let Some(bounds) = frame.subject
            && !crate::editor::preview::bounds_fit_view(
                bounds,
                frame.camera,
                frame.view.0,
                frame.view.1,
            )
        {
            failures.push(format!(
                "{what}: bounds ({:.1},{:.1})..({:.1},{:.1}) zoom {}% view {}x{} camera ({:.1},{:.1})",
                bounds.min_x,
                bounds.min_y,
                bounds.max_x,
                bounds.max_y,
                frame.camera.zoom_percent(),
                frame.view.0,
                frame.view.1,
                frame.camera.x,
                frame.camera.y
            ));
        }
    };

    let graphic_of = |table: &str, record: &Record, file: &str| -> i64 {
        project
            .schema(table)
            .and_then(|schema| {
                schema
                    .fields
                    .iter()
                    .find(|field| {
                        field
                            .roles
                            .iter()
                            .any(|role| matches!(role, Role::Graphic(Some(gfx)) if gfx == file))
                    })
                    .and_then(|field| match record.get(&field.name) {
                        Some(Value::Int(value)) => Some(*value),
                        _ => None,
                    })
            })
            .unwrap_or(0)
    };

    // Every NPC standing frame.
    let mut npc_checked = 0usize;
    for (key, record) in project.tables.get("npcs").expect("npcs") {
        let graphic = graphic_of("npcs", record, "gfx021");
        let frame = crate::editor::preview::npc_preview_frame_scene(
            graphic,
            Direction::Down,
            eostudio_render::NpcAction::Stand,
            0,
            &source,
            ground,
        );
        if frame.subject.is_some() {
            npc_checked += 1;
            check(
                format!("NPC {key} graphic {graphic}"),
                &frame,
                &mut failures,
            );
        }
    }
    assert!(npc_checked >= 100, "NPC previews checked {npc_checked}");

    // Every item pane the editor shows.
    let mut item_checked = 0usize;
    for (key, record) in project.tables.get("items").expect("items") {
        let graphic = graphic_of("items", record, "gfx023");
        let size = crate::editor::preview::item_size_value(&project, record);
        for pane in project.item_previews(record) {
            let frame = match pane {
                eostudio_core::schema::PreviewPane::Inventory => {
                    crate::editor::preview::item_inventory_preview_frame(graphic, size, &source)
                }
                eostudio_core::schema::PreviewPane::Ground => {
                    crate::editor::preview::item_ground_preview_frame(graphic, &source, ground)
                }
                eostudio_core::schema::PreviewPane::Equipment => {
                    let Some(doll) = crate::editor::preview::item_doll(&project, record) else {
                        continue;
                    };
                    let gender = project
                        .item_gender(record)
                        .map(|male| {
                            if male {
                                eostudio_render::Gender::Male
                            } else {
                                eostudio_render::Gender::Female
                            }
                        })
                        .unwrap_or(eostudio_render::Gender::Female);
                    crate::editor::preview::item_character_preview_frame(
                        doll,
                        gender,
                        Direction::Down,
                        &source,
                        ground,
                    )
                }
            };
            item_checked += 1;
            check(
                format!("ITEM {key} graphic {graphic} {pane:?}"),
                &frame,
                &mut failures,
            );
        }
    }
    assert!(item_checked >= 100, "item previews checked {item_checked}");

    // Every spell effect frame.
    let mut spell_checked = 0usize;
    for (key, record) in project.tables.get("spells").expect("spells") {
        let graphic = graphic_of("spells", record, "gfx024");
        if graphic <= 0 {
            continue;
        }
        let frames = u8::try_from(graphic - 1)
            .ok()
            .and_then(eostudio_render::effect_timing)
            .map_or(1, |timing| timing.frames.max(1));
        for frame in 0..frames {
            let rendered = crate::editor::preview::spell_preview_frame_scene(
                graphic,
                u32::from(frame),
                &source,
                ground,
            );
            spell_checked += 1;
            check(
                format!("SPELL {key} graphic {graphic} frame {frame}"),
                &rendered,
                &mut failures,
            );
        }
    }
    assert!(
        spell_checked >= 31,
        "spell preview frames checked {spell_checked}"
    );

    if !failures.is_empty() {
        panic!(
            "{} record preview graphic(s) exceed their viewport:\n{}",
            failures.len(),
            failures
                .iter()
                .take(30)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

#[test]
fn ux_fix1_record_previews_render_visible_art() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-fix1-record-sweep", 1100, 720) else {
        eprintln!("skipping ux_fix1_record_previews_render_visible_art: test data is missing");
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let ground = crate::iso_stage::ground_tile(&project, &source);
    let mut failures = Vec::new();

    // NPC preview: a spread across the whole table plus every translucent
    // wraith graphic (85, 99, 171), including Ancient Wraith's blank stand
    // frame that must fall back to a visible frame.
    let all_npc_keys = m47_v1_sorted_keys(&project, "npcs");
    let mut npc_checked = 0usize;
    for (index, key) in all_npc_keys.iter().enumerate() {
        let graphic = project
            .tables
            .get("npcs")
            .and_then(|npcs| npcs.get(key))
            .map(|record| ux_fix1_graphic_of(&project, "npcs", record, "gfx021"))
            .unwrap_or(0);
        if index % 5 != 0 && !matches!(graphic, 85 | 99 | 171) {
            continue;
        }
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "npcs", key);
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Npc(preview)) = editor.preview.as_ref() else {
            failures.push(format!("NPC {key}: no preview"));
            continue;
        };
        let graphic = preview.state.borrow().graphic;
        let viewport = preview.viewport;
        let scene = h.ui()[viewport].renderer().scene().clone();
        let camera = h.ui()[viewport].renderer().camera();
        let rect = h.widget_rect(viewport).expect("npc preview viewport");
        let Some(base) = eostudio_core::gfx_ids::npc_standing_frame(graphic) else {
            continue;
        };
        if source.size(BitmapRef::new(21, base)).is_none() {
            continue;
        }
        npc_checked += 1;
        let stage = crate::iso_stage::iso_stage(
            &source,
            ground,
            crate::editor::preview::NPC_PREVIEW_WIDTH as i32,
            crate::editor::preview::NPC_PREVIEW_HEIGHT as i32,
        );
        let base_scene = crate::iso_stage::with_sprites(stage, Vec::new());
        let full = ux_fix1_rasterise(
            &scene,
            &source,
            rect.width as u32,
            rect.height as u32,
            camera,
        );
        let base_img = ux_fix1_rasterise(
            &base_scene,
            &source,
            rect.width as u32,
            rect.height as u32,
            camera,
        );
        if ux_fix1_diff_pixels(&full, &base_img) == 0 {
            failures.push(format!(
                "NPC {key} graphic {graphic}: preview has no visible sprite pixels"
            ));
        }
    }
    assert!(npc_checked >= 50, "NPC preview sweep checked {npc_checked}");

    // Item preview: 60 inventory, 60 ground and 60 equipment records, chosen
    // from the records whose graphics exist in the project.
    let items_schema = project.schema("items").expect("items schema");
    let mut inventory_keys = BTreeSet::new();
    let mut ground_keys = BTreeSet::new();
    let mut equipment_keys = BTreeSet::new();
    let pick_previews = |record: &Record| project.item_previews(record);
    for key in m47_v1_sorted_keys(&project, "items") {
        let Some(record) = project
            .tables
            .get("items")
            .and_then(|items| items.get(&key))
        else {
            continue;
        };
        let previews = pick_previews(record);
        let graphic = ux_fix1_graphic_of(&project, "items", record, "gfx023");
        if previews.contains(&eostudio_core::schema::PreviewPane::Inventory)
            && inventory_keys.len() < 60
            && eostudio_render::effects::inventory_icon(graphic)
                .is_some_and(|(icon, _)| source.size(icon).is_some())
        {
            inventory_keys.insert(key.clone());
        }
        if previews.contains(&eostudio_core::schema::PreviewPane::Ground)
            && ground_keys.len() < 60
            && eostudio_render::effects::ground_item_resource(graphic, 1, false)
                .is_some_and(|resource| source.size(BitmapRef::new(23, resource)).is_some())
        {
            ground_keys.insert(key.clone());
        }
        if previews.contains(&eostudio_core::schema::PreviewPane::Equipment)
            && equipment_keys.len() < 60
            && project
                .item_paperdoll(record)
                .and_then(eostudio_render::EquipSlot::from_sheet_kind)
                .and_then(|slot| eostudio_render::doll_from_item(record, items_schema, slot))
                .is_some()
        {
            equipment_keys.insert(key.clone());
        }
    }
    let mut item_candidates: BTreeSet<Key> = BTreeSet::new();
    item_candidates.extend(inventory_keys.iter().cloned());
    item_candidates.extend(ground_keys.iter().cloned());
    item_candidates.extend(equipment_keys.iter().cloned());
    let mut inventory_checked = 0usize;
    let mut ground_checked = 0usize;
    let mut equipment_checked = 0usize;
    for key in &item_candidates {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "items", key);
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Item(preview)) = editor.preview.as_ref() else {
            failures.push(format!("ITEM {key}: no preview"));
            continue;
        };
        let (graphic, size, equipment, gender, previews) = {
            let state = preview.state.borrow();
            (
                state.graphic,
                state.size,
                state.equipment,
                state.gender,
                state.previews.clone(),
            )
        };
        if inventory_keys.contains(key) {
            inventory_checked += 1;
            let viewport = preview.icon_viewport;
            let scene = h.ui()[viewport].renderer().scene().clone();
            let camera = h.ui()[viewport].renderer().camera();
            let rect = h.widget_rect(viewport).expect("item inventory viewport");
            let mut base_scene = scene.clone();
            base_scene.sprites.retain(|sprite| sprite.src.gfx != 23);
            let full = ux_fix1_rasterise(
                &scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            let base_img = ux_fix1_rasterise(
                &base_scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            if ux_fix1_diff_pixels(&full, &base_img) == 0 {
                failures.push(format!(
                    "ITEM {key} inventory graphic {graphic}: icon not visible"
                ));
            }
        }
        if ground_keys.contains(key) {
            ground_checked += 1;
            let viewport = preview.ground_viewport;
            let scene = h.ui()[viewport].renderer().scene().clone();
            let camera = h.ui()[viewport].renderer().camera();
            let rect = h.widget_rect(viewport).expect("item ground viewport");
            let stage = crate::iso_stage::iso_stage(
                &source,
                ground,
                crate::editor::preview::ITEM_GROUND_VIEWPORT.0,
                crate::editor::preview::ITEM_GROUND_VIEWPORT.1,
            );
            let base_scene = crate::iso_stage::with_sprites(stage, Vec::new());
            let full = ux_fix1_rasterise(
                &scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            let base_img = ux_fix1_rasterise(
                &base_scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            if ux_fix1_diff_pixels(&full, &base_img) == 0 {
                failures.push(format!(
                    "ITEM {key} ground graphic {graphic}: ground item not visible"
                ));
            }
        }
        if equipment_keys.contains(key) {
            equipment_checked += 1;
            let Some(doll) = equipment else {
                failures.push(format!("ITEM {key}: equipment preview has no doll graphic"));
                continue;
            };
            let viewport = preview.character_viewport;
            let scene = h.ui()[viewport].renderer().scene().clone();
            let camera = h.ui()[viewport].renderer().camera();
            let rect = h.widget_rect(viewport).expect("item equipment viewport");
            let stage = crate::iso_stage::iso_stage(
                &source,
                ground,
                crate::editor::preview::ITEM_CHARACTER_VIEWPORT.0,
                crate::editor::preview::ITEM_CHARACTER_VIEWPORT.1,
            );
            let anchor = crate::gfx_preview::character_stage_anchor(stage.anchor);
            let base_sprites = eostudio_render::character_sprites(
                eostudio_render::Appearance::new(gender),
                eostudio_render::Equipment::none(),
                Direction::Down,
                eostudio_render::CharacterAction::Stand,
                0,
                anchor,
                &source,
            );
            let base_scene = crate::iso_stage::with_sprites(stage, base_sprites);
            let full = ux_fix1_rasterise(
                &scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            let base_img = ux_fix1_rasterise(
                &base_scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            if ux_fix1_diff_pixels(&full, &base_img) == 0 {
                failures.push(format!(
                    "ITEM {key} equipment {doll:?} size {size}: item layer not visible (gender {gender:?}, previews {previews:?})"
                ));
            }
        }
    }
    assert!(
        inventory_checked >= 50 && ground_checked >= 50 && equipment_checked >= 50,
        "item preview sweep checked inventory {inventory_checked}, ground {ground_checked}, equipment {equipment_checked}"
    );

    // Spell effect preview: every spell record. Falling effects start on their
    // last frame so the effect is visible in the compact viewport immediately.
    let mut spell_checked = 0usize;
    for key in m47_v1_sorted_keys(&project, "spells") {
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, "spells", &key);
        let editor = w2_editor(&h, &doc);
        let Some(RecordPreview::Spell(preview)) = editor.preview.as_ref() else {
            failures.push(format!("SPELL {key}: no preview"));
            continue;
        };
        let graphic = preview.state.borrow().graphic;
        if graphic <= 0 {
            continue;
        }
        let viewport = preview.viewport;
        let scene = h.ui()[viewport].renderer().scene().clone();
        let camera = h.ui()[viewport].renderer().camera();
        let rect = h.widget_rect(viewport).expect("spell viewport");
        let stage = crate::iso_stage::iso_stage(
            &source,
            ground,
            crate::editor::preview::SPELL_PREVIEW_WIDTH as i32,
            crate::editor::preview::SPELL_PREVIEW_HEIGHT as i32,
        );
        let anchor = crate::gfx_preview::character_stage_anchor(stage.anchor);
        let base_sprites = eostudio_render::character_sprites(
            eostudio_render::Appearance::new(eostudio_render::Gender::Female),
            eostudio_render::Equipment::none(),
            Direction::Down,
            eostudio_render::CharacterAction::Stand,
            0,
            anchor,
            &source,
        );
        let base_scene = crate::iso_stage::with_sprites(stage, base_sprites);
        let full = ux_fix1_rasterise(
            &scene,
            &source,
            rect.width as u32,
            rect.height as u32,
            camera,
        );
        let base_img = ux_fix1_rasterise(
            &base_scene,
            &source,
            rect.width as u32,
            rect.height as u32,
            camera,
        );
        if !scene.sprites.iter().any(|sprite| sprite.src.gfx == 24) {
            failures.push(format!(
                "SPELL {key} graphic {graphic}: preview has no effect sprite"
            ));
            continue;
        }
        spell_checked += 1;
        if ux_fix1_diff_pixels(&full, &base_img) == 0 {
            failures.push(format!(
                "SPELL {key} graphic {graphic}: effect is not visible over the target"
            ));
        }
    }
    assert!(
        spell_checked >= 31,
        "spell preview sweep checked {spell_checked}"
    );

    ux_fix1_finish(&failures, "record");
}

#[allow(clippy::too_many_arguments)]
fn ux_fix1_map_scene_diff(
    project: &Project,
    source: &crate::bitmap_source::AppBitmapSource,
    map: &map_model::MapDocument,
    options: &eostudio_render::MapRenderOptions,
    show_npcs: bool,
    show_items: bool,
) -> usize {
    let clock = Clock::from_ticks(0);
    let (scene, camera) = map_doc::build_scene_for_map(
        map,
        project,
        source,
        options,
        &clock,
        false,
        show_npcs,
        show_items,
        None,
        (200, 160),
        100,
    );
    let (base_scene, _) = map_doc::build_scene_for_map(
        map,
        project,
        source,
        options,
        &clock,
        false,
        false,
        false,
        None,
        (200, 160),
        100,
    );
    let full = ux_fix1_rasterise(&scene, source, 200, 160, camera);
    let base_img = ux_fix1_rasterise(&base_scene, source, 200, 160, camera);
    ux_fix1_diff_pixels(&full, &base_img)
}

#[test]
fn ux_fix1_graphics_and_map_markers_render_visible_art() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-fix1-gfx-sweep", 1100, 720) else {
        eprintln!(
            "skipping ux_fix1_graphics_and_map_markers_render_visible_art: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let ground = crate::iso_stage::ground_tile(&project, &source);
    let mut failures = Vec::new();

    // Graphics browser preview across every library (all entries for the
    // compact NPC/effect/icon/body libraries, a 30-entry sample for large ones).
    let mut gfx_files: Vec<String> = project.graphics.files.keys().cloned().collect();
    gfx_files.sort();
    let mut gfx_checked = 0usize;
    let mut saw_wraith_entry = false;
    let mut saw_falling_effect_entry = false;
    for file in &gfx_files {
        let file = file.as_str();
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_gfx(&mut h, file);
        let max_entries = match file {
            "gfx021" | "gfx024" | "gfx025" | "gfx008" => usize::MAX,
            _ => 30usize,
        };
        let count = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.gfx.as_ref())
            .map_or(0, |gfx| gfx.entries.len().min(max_entries));
        for row in 0..count {
            h.send(Msg::Gfx(GfxMsg::DocSelect {
                doc: doc.clone(),
                row,
            }));
            h.paint();
            let (
                entry,
                kind,
                iso_ground,
                direction,
                character_action,
                animate,
                clock,
                viewport,
                image_preview,
            ) = {
                let gfx = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.gfx.as_ref())
                    .expect("gfx document");
                let Some(entry_index) = gfx.selected else {
                    continue;
                };
                (
                    gfx.entries[entry_index].clone(),
                    gfx.kind,
                    gfx.iso_ground,
                    gfx.direction,
                    gfx.character_action,
                    gfx.animate,
                    gfx.clock,
                    gfx.preview,
                    gfx.image_preview,
                )
            };
            let Some(full_image) = crate::gfx_preview::entry_full_image(&source, file, &entry)
            else {
                continue;
            };
            if !crate::gfx_preview::image_has_visible_pixels(&full_image) {
                continue;
            }
            gfx_checked += 1;
            if file == "gfx021" && entry.id == 171 {
                saw_wraith_entry = true;
            }
            if file == "gfx024" && matches!(entry.id, 14 | 21 | 23) {
                saw_falling_effect_entry = true;
            }
            let plain = gfx_lib::is_interface_library(file)
                || crate::gfx_preview::entry_is_plain_bitmap(&source, file, &entry);
            if plain {
                let image = if gfx_lib::is_interface_library(file) {
                    crate::gfx_preview::entry_interface_preview(
                        &source,
                        file,
                        &entry,
                        crate::gfx_doc::GFX_PREVIEW_SIZE.0 as u32,
                        crate::gfx_doc::GFX_PREVIEW_SIZE.1 as u32,
                    )
                } else {
                    crate::gfx_preview::entry_plain_preview(
                        &source,
                        file,
                        &entry,
                        crate::gfx_doc::GFX_PREVIEW_SIZE.0 as u32,
                        crate::gfx_doc::GFX_PREVIEW_SIZE.1 as u32,
                    )
                };
                let shown = image_preview.is_some_and(|handle| h.ui()[handle].is_visible());
                if !shown
                    || image
                        .is_none_or(|image| !crate::gfx_preview::image_has_visible_pixels(&image))
                {
                    failures.push(format!(
                        "GFX {file} entry {} plain preview is blank or hidden",
                        entry.id
                    ));
                }
                continue;
            }
            let scene = h.ui()[viewport].renderer().scene().clone();
            let camera = h.ui()[viewport].renderer().camera();
            let rect = h.widget_rect(viewport).expect("gfx preview viewport");
            let base_scene = match kind {
                crate::gfx_doc::GfxDocKind::Icons => {
                    let mut base = scene.clone();
                    base.sprites.retain(|sprite| sprite.src.gfx != 25);
                    base
                }
                crate::gfx_doc::GfxDocKind::Paperdoll(kind) => {
                    let stage = crate::iso_stage::iso_stage(&source, iso_ground, 220, 200);
                    let male = gfx_lib::paperdoll_is_male(file);
                    let mut appearance = eostudio_render::Appearance::new(if male {
                        eostudio_render::Gender::Male
                    } else {
                        eostudio_render::Gender::Female
                    });
                    if kind == gfx_lib::SheetKind::Hair {
                        appearance.hair_style = 0;
                        appearance.hair_color = 0;
                    }
                    let sprites = eostudio_render::character_sprites(
                        appearance,
                        eostudio_render::Equipment::none(),
                        direction,
                        character_action,
                        if animate {
                            (clock.animate_passes() % 4) as u8
                        } else {
                            0
                        },
                        crate::gfx_preview::character_stage_anchor(stage.anchor),
                        &source,
                    );
                    crate::iso_stage::with_sprites(stage, sprites)
                }
                _ if source.is_map_library(file) => {
                    let layer = source.map_layer_for_file(file).expect("map layer");
                    if layer.pass == eostudio_core::schema::DrawPass::Ground {
                        eostudio_render::Scene {
                            sprites: Vec::new(),
                            lines: scene.lines.clone(),
                            clear: scene.clear,
                        }
                    } else {
                        crate::iso_stage::iso_stage(&source, ground, 220, 200).scene
                    }
                }
                _ => crate::iso_stage::iso_stage(&source, ground, 220, 200).scene,
            };
            let full = ux_fix1_rasterise(
                &scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            let base_img = ux_fix1_rasterise(
                &base_scene,
                &source,
                rect.width as u32,
                rect.height as u32,
                camera,
            );
            if ux_fix1_diff_pixels(&full, &base_img) == 0 {
                failures.push(format!(
                    "GFX {file} entry {} kind {kind:?}: preview has no visible art",
                    entry.id
                ));
            }
        }
    }
    assert!(
        gfx_checked >= 50,
        "graphics preview sweep checked {gfx_checked}"
    );
    assert!(saw_wraith_entry, "graphics sweep selected NPC graphic 171");
    assert!(
        saw_falling_effect_entry,
        "graphics sweep selected falling effect entries"
    );

    // Map entity markers: put the Ancient Wraith map first, then sample NPC
    // and item spawns across small maps.
    let schema = project.map_schema().expect("map schema");
    let mut map_keys: Vec<Key> = project.map_documents.keys().cloned().collect();
    map_keys.sort_by(|a, b| a.as_str().cmp(b.as_str()));
    if let Some(position) = map_keys
        .iter()
        .position(|key| key.as_str() == "ghost_mansion_4_2")
        && position != 0
    {
        let key = map_keys.remove(position);
        map_keys.insert(0, key);
    }
    let mut npc_markers_checked = 0usize;
    let mut item_markers_checked = 0usize;
    let mut saw_wraith_marker = false;
    if let Some(layer) = map_model::entity_layer_by_role(schema, "npc_spawn") {
        for map_key in &map_keys {
            if npc_markers_checked >= 55 {
                break;
            }
            let map = &project.map_documents[map_key];
            let width = map_model::map_width(map, schema);
            let height = map_model::map_height(map, schema);
            if width * height > 48 * 48 {
                continue;
            }
            for record in map_model::entity_layer_records(map, &layer.key) {
                if npc_markers_checked >= 55 {
                    break;
                }
                let Some(tile) = map_model::entity_coord(&layer.fields, record) else {
                    continue;
                };
                if tile.0 < 0 || tile.1 < 0 || tile.0 >= width || tile.1 >= height {
                    continue;
                }
                let Some(reference) = map_model::entity_first_ref(layer, record) else {
                    continue;
                };
                let Some(graphic) =
                    map_doc::npc_graphic_from_ref(&project, &reference.table, reference.value)
                else {
                    continue;
                };
                let Some(base) = eostudio_core::gfx_ids::npc_standing_frame(graphic) else {
                    continue;
                };
                if source.size(BitmapRef::new(21, base)).is_none() {
                    continue;
                }
                if map_key.as_str() == "ghost_mansion_4_2" && graphic == 171 {
                    saw_wraith_marker = true;
                }
                let options = eostudio_render::MapRenderOptions::default()
                    .with_center(tile.0, tile.1)
                    .with_animation(false);
                npc_markers_checked += 1;
                if ux_fix1_map_scene_diff(&project, &source, map, &options, true, false) == 0 {
                    failures.push(format!(
                        "MAP {map_key} NPC spawn at {tile:?} graphic {graphic}: marker not visible"
                    ));
                }
            }
        }
    }
    if let Some(layer) = map_model::entity_layer_by_role(schema, "item_spawn") {
        for map_key in &map_keys {
            if item_markers_checked >= 55 {
                break;
            }
            let map = &project.map_documents[map_key];
            let width = map_model::map_width(map, schema);
            let height = map_model::map_height(map, schema);
            if width * height > 48 * 48 {
                continue;
            }
            for record in map_model::entity_layer_records(map, &layer.key) {
                if item_markers_checked >= 55 {
                    break;
                }
                let Some(tile) = map_model::entity_coord(&layer.fields, record) else {
                    continue;
                };
                if tile.0 < 0 || tile.1 < 0 || tile.0 >= width || tile.1 >= height {
                    continue;
                }
                let Some(reference) = map_model::entity_first_ref(layer, record) else {
                    continue;
                };
                let Some((graphic, is_gold)) =
                    map_doc::item_graphic_from_ref(&project, &reference.table, reference.value)
                else {
                    continue;
                };
                let amount = i64::from(map_model::entity_amount(layer, record).max(1));
                let Some(resource) =
                    eostudio_render::effects::ground_item_resource(graphic, amount, is_gold)
                else {
                    continue;
                };
                if source.size(BitmapRef::new(23, resource)).is_none() {
                    continue;
                }
                let options = eostudio_render::MapRenderOptions::default()
                    .with_center(tile.0, tile.1)
                    .with_animation(false);
                item_markers_checked += 1;
                if ux_fix1_map_scene_diff(&project, &source, map, &options, false, true) == 0 {
                    failures.push(format!(
                        "MAP {map_key} item spawn at {tile:?} graphic {graphic}: marker not visible"
                    ));
                }
            }
        }
    }
    assert!(
        npc_markers_checked >= 50 && item_markers_checked >= 50,
        "map marker sweep checked NPCs {npc_markers_checked}, items {item_markers_checked}"
    );
    assert!(saw_wraith_marker, "map marker sweep checked Ancient Wraith");

    ux_fix1_finish(&failures, "graphics/map");
}

#[test]
#[ignore = "UX fix1 preview screenshots (writes PNGs to target/review; run with --ignored)"]
fn ux_fix1_previews_screenshots() {
    for (size, width, height) in [("1024", 1024, 768), ("1920", 1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("ux-fix1-shots-{size}"), width, height)
        else {
            eprintln!("skipping ux_fix1_previews_screenshots: test data is missing");
            return;
        };
        let project = h.app().open.as_ref().expect("project").project.clone();
        let settle = |h: &mut Harness<App>| {
            h.paint();
            h.paint();
        };
        let shot = |h: &mut Harness<App>, name: &str| {
            settle(h);
            save_app_screenshot(h, &format!("ux-fix1-{size}-{name}.png"));
        };

        // Ancient Wraith NPC editor: fallback visible frame, translucent.
        let wraith_key = m47_v1_sorted_keys(&project, "npcs")
            .into_iter()
            .find(|key| {
                project
                    .tables
                    .get("npcs")
                    .and_then(|npcs| npcs.get(key))
                    .is_some_and(|record| {
                        ux_fix1_graphic_of(&project, "npcs", record, "gfx021") == 171
                    })
            })
            .expect("Ancient Wraith record");
        m47_v1_close_all_docs(&mut h);
        let _ = m47_v1_open_record(&mut h, "npcs", &wraith_key);
        w2_settle_thumbs(&mut h);
        w2_scroll_top(
            &mut h,
            &DocKey::Record {
                table: "npcs".to_owned(),
                key: wraith_key,
            },
        );
        shot(&mut h, "npc-wraith");

        // Equipment item editor with Inv, Ground and Equipment previews.
        let source = h.app().bitmaps.clone().expect("bitmap source");
        if let Some(item_key) = scan_equipment_item(&project, &source) {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "items", &item_key);
            w2_settle_thumbs(&mut h);
            w2_scroll_top(&mut h, &doc);
            shot(&mut h, "item-preview");
        }

        // Fire Ball spell: falling effect starts visible over the target.
        if let Some(spell_key) = m47_v1_sorted_keys(&project, "spells")
            .into_iter()
            .find(|key| {
                project
                    .tables
                    .get("spells")
                    .and_then(|spells| spells.get(key))
                    .is_some_and(|record| {
                        ux_fix1_graphic_of(&project, "spells", record, "gfx024") == 14
                    })
            })
        {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "spells", &spell_key);
            w2_settle_thumbs(&mut h);
            w2_scroll_top(&mut h, &doc);
            shot(&mut h, "spell-effect");
        }

        // Graphics browser: NPC entry 171 and effect entry 14.
        for (file, wanted, name) in [
            ("gfx021", 171u32, "gfx-npc-wraith"),
            ("gfx024", 14u32, "gfx-effect"),
        ] {
            if !project.graphics.files.contains_key(file) {
                continue;
            }
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_gfx(&mut h, file);
            let row = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .and_then(|gfx| gfx.entries.iter().position(|entry| entry.id == wanted));
            if let Some(row) = row {
                h.send(Msg::Gfx(GfxMsg::DocSelect {
                    doc: doc.clone(),
                    row,
                }));
                h.paint();
                shot(&mut h, name);
            }
        }

        // Map editor: Ancient Wraith spawn markers on Ghost Mansion #4.
        if let Some(map_key) = project
            .map_documents
            .keys()
            .find(|key| key.as_str() == "ghost_mansion_4_2")
            .cloned()
        {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_map(&mut h, &map_key);
            let spawn_tile = project.map_schema().and_then(|schema| {
                let layer = map_model::entity_layer_by_role(schema, "npc_spawn")?;
                let map = project.map_documents.get(&map_key)?;
                map_model::entity_layer_records(map, &layer.key)
                    .iter()
                    .find_map(|record| {
                        let reference = map_model::entity_first_ref(layer, record)?;
                        let graphic = map_doc::npc_graphic_from_ref(
                            &project,
                            &reference.table,
                            reference.value,
                        )?;
                        (graphic == 171)
                            .then(|| map_model::entity_coord(&layer.fields, record))
                            .flatten()
                    })
            });
            if let Some(tile) = spawn_tile {
                h.send(Msg::Map(MapMsg::CenterOn {
                    doc: doc.clone(),
                    tile: Some(tile),
                }));
                h.run_timers_after(Duration::from_millis(250));
                shot(&mut h, "map-wraith-marker");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// UX polish: consistent preview labels and Title Case record captions (U31)
// ---------------------------------------------------------------------------

fn ux_polish_caption_is_title_case(caption: &str) -> bool {
    caption
        .split_whitespace()
        .filter(|word| !word.is_empty())
        .all(|word| {
            word.chars()
                .next()
                .is_some_and(|ch| ch.is_uppercase() || ch.is_ascii_digit() || ch == '(')
        })
}

#[test]
fn ux_polish_preview_labels_and_record_captions_are_consistent() {
    let Some((mut h, _temp, _hooks)) = open_project("ux-polish-labels", 1024, 768) else {
        eprintln!(
            "skipping ux_polish_preview_labels_and_record_captions_are_consistent: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();

    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .find(|key| {
            project
                .tables
                .get("items")
                .and_then(|items| items.get(key))
                .is_some_and(|record| {
                    let previews = project.item_previews(record);
                    previews.contains(&eostudio_core::schema::PreviewPane::Inventory)
                        && previews.contains(&eostudio_core::schema::PreviewPane::Ground)
                        && previews.contains(&eostudio_core::schema::PreviewPane::Equipment)
                })
        })
        .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
        .expect("an item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    let preview = w2_editor(&h, &item_doc)
        .preview
        .clone()
        .expect("item preview");
    let RecordPreview::Item(item) = preview else {
        panic!("item editor has an item preview");
    };
    assert_eq!(h.ui()[item.inventory_label].caption(), "Inventory");
    assert_eq!(h.ui()[item.ground_label].caption(), "Ground");
    assert_eq!(h.ui()[item.character_label].caption(), "Equipment");
    assert_eq!(h.ui()[item.direction_label].caption(), "Direction:");
    for label in h.widgets::<Label>() {
        if h.ui()[label].is_visible() {
            let caption = h.ui()[label].caption();
            assert_ne!(caption, "Inv.", "no abbreviated preview label");
        }
    }

    m47_v1_close_all_docs(&mut h);
    let npc_key = m47_v1_sorted_keys(&project, "npcs")
        .first()
        .cloned()
        .expect("an npc");
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    let preview = w2_editor(&h, &npc_doc)
        .preview
        .clone()
        .expect("npc preview");
    let RecordPreview::Npc(npc) = preview else {
        panic!("NPC editor has an NPC preview");
    };
    assert_eq!(h.ui()[npc.direction_label].caption(), "Direction:");
    assert_eq!(h.ui()[npc.action_label].caption(), "Action:");

    m47_v1_close_all_docs(&mut h);
    let spell_key = m47_v1_sorted_keys(&project, "spells")
        .first()
        .cloned()
        .expect("a spell");
    let spell_doc = m47_v1_open_record(&mut h, "spells", &spell_key);
    let editor = w2_editor(&h, &spell_doc);
    let RecordPreview::Spell(spell) = editor.preview.clone().expect("spell preview") else {
        panic!("spell editor has a spell preview");
    };
    assert_eq!(h.ui()[spell.group].caption(), "Effect Preview");

    // Sweep every record editor: tab and group captions are Title Case, and
    // the renamed captions are present.
    for (table, expected_group) in [
        ("items", ""),
        ("npcs", ""),
        ("spells", "Effect Preview"),
        ("classes", "Stat Curve"),
        ("shops", ""),
        ("inns", "Alternate Spawn"),
        ("skill_masters", "Skill Requirements"),
    ] {
        let Some(key) = m47_v1_sorted_keys(&project, table).first().cloned() else {
            continue;
        };
        m47_v1_close_all_docs(&mut h);
        let doc = m47_v1_open_record(&mut h, table, &key);
        let editor = w2_editor(&h, &doc);
        let mut captions: Vec<String> = editor.tab_captions();
        for tab in &editor.tab_layouts {
            if !tab.caption.is_empty() {
                captions.push(tab.caption.clone());
            }
            for section in &tab.sections {
                if !section.caption.is_empty() {
                    captions.push(section.caption.clone());
                }
            }
        }
        for md in editor.master_details.values() {
            captions.push(h.ui()[md.detail_group].caption().to_owned());
        }
        if let Some(preview) = editor.preview.as_ref() {
            let group = match preview {
                RecordPreview::Npc(preview) => preview.group,
                RecordPreview::Item(preview) => preview.group,
                RecordPreview::Spell(preview) => preview.group,
            };
            captions.push(h.ui()[group].caption().to_owned());
        }
        for caption in &captions {
            assert!(
                ux_polish_caption_is_title_case(caption),
                "{table}: record caption should be Title Case: {caption:?}"
            );
        }
        for meta in editor.field_meta.values() {
            for abbreviated in [
                "Max amount",
                "Min level",
                "Max level",
                "Lvl",
                "Req.",
                "Inv.",
            ] {
                assert_ne!(
                    meta.label, abbreviated,
                    "{table}: abbreviated field label should be spelled out"
                );
            }
        }
        if !expected_group.is_empty() {
            assert!(
                captions.iter().any(|caption| caption == expected_group),
                "{table}: expected caption {expected_group:?} in {captions:?}"
            );
        }
        if table == "inns" {
            assert!(
                !captions.iter().any(|caption| caption == "Alternate spawn"),
                "inn group caption is Title Case"
            );
        }
        if table == "classes" {
            assert!(
                captions.iter().any(|caption| caption == "Stat Curve"),
                "class derived-stat tab caption is Title Case: {captions:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// W5: preview caption clearance, compact inn header, range/unit and wording
// ---------------------------------------------------------------------------

fn w5_scalar_cell(
    editor: &crate::editor::record::RecordEditor,
    path: &FieldPath,
) -> Option<crate::editor::record::ScalarCell> {
    let mut cells = editor.header_cells().to_vec();
    for tab in &editor.tab_layouts {
        for section in &tab.sections {
            for item in &section.items {
                if let crate::editor::record::TabItem::Scalar(cell) = item {
                    cells.push(cell.clone());
                }
            }
        }
    }
    for detail in editor.master_details.values() {
        cells.extend(detail.detail_cells.iter().cloned());
    }
    cells.into_iter().find(|cell| &cell.path == path)
}

#[test]
fn w5_records_preview_labels_clear_caption_and_inn_header_is_compact() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("w5-records-geometry-{width}"), width, height)
        else {
            eprintln!(
                "skipping w5_records_preview_labels_clear_caption_and_inn_header_is_compact: test data is missing"
            );
            return;
        };
        let project = h.app().open.as_ref().expect("project").project.clone();

        // Item preview: labels and viewports sit below the Preview caption
        // band, and the labels do not overlap their viewports.
        let item_key = m47_v1_sorted_keys(&project, "items")
            .into_iter()
            .find(|key| {
                project
                    .tables
                    .get("items")
                    .and_then(|items| items.get(key))
                    .is_some_and(|record| {
                        let previews = project.item_previews(record);
                        previews.contains(&eostudio_core::schema::PreviewPane::Inventory)
                            && previews.contains(&eostudio_core::schema::PreviewPane::Ground)
                            && previews.contains(&eostudio_core::schema::PreviewPane::Equipment)
                    })
            })
            .or_else(|| m47_v1_sorted_keys(&project, "items").first().cloned())
            .expect("an item");
        let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
        w2_settle_thumbs(&mut h);
        let editor = w2_editor(&h, &item_doc);
        let RecordPreview::Item(item) = editor.preview.clone().expect("item preview") else {
            panic!("item editor has an item preview");
        };
        let group = h.widget_rect(item.group).expect("item preview group");
        let caption_height = h.ui().text_size("0", false).height;
        let caption_bottom = group.y + caption_height + 2;
        for (name, label, viewport) in [
            ("inventory", item.inventory_label, item.icon_viewport),
            ("ground", item.ground_label, item.ground_viewport),
            ("equipment", item.character_label, item.character_viewport),
        ] {
            if !h.ui()[label].is_visible() {
                continue;
            }
            let label_rect = h.widget_rect(label).expect("preview label");
            let view_rect = h.widget_rect(viewport).expect("preview viewport");
            assert!(
                label_rect.y >= caption_bottom && view_rect.y >= caption_bottom,
                "{width}: {name} preview clears the Preview caption band ({caption_bottom}): label {label_rect:?}, view {view_rect:?}"
            );
            assert!(
                label_rect.bottom() <= view_rect.y,
                "{width}: {name} label {label_rect:?} sits above its viewport {view_rect:?}"
            );
        }
        for direction in &item.direction_buttons {
            if h.ui()[*direction].is_visible() {
                let rect = h.widget_rect(*direction).expect("direction button");
                assert!(
                    rect.y >= caption_bottom,
                    "{width}: item direction button clears the caption band: {rect:?}"
                );
            }
        }
        assert!(
            editor.layout_violations(h.ui(), 4).is_empty(),
            "{width}: item preview layout violations: {:#?}",
            editor.layout_violations(h.ui(), 4)
        );

        // NPC and spell previews: every control clears the group caption.
        m47_v1_close_all_docs(&mut h);
        let npc_key = m47_v1_sorted_keys(&project, "npcs")
            .first()
            .cloned()
            .expect("an npc");
        let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
        w2_settle_thumbs(&mut h);
        let editor = w2_editor(&h, &npc_doc);
        let RecordPreview::Npc(npc) = editor.preview.clone().expect("npc preview") else {
            panic!("NPC editor has an NPC preview");
        };
        let npc_group = h.widget_rect(npc.group).expect("NPC preview group");
        let npc_caption_bottom = npc_group.y + caption_height + 2;
        for (name, rect) in [
            ("viewport", h.widget_rect(npc.viewport)),
            ("direction label", h.widget_rect(npc.direction_label)),
            ("action label", h.widget_rect(npc.action_label)),
            ("animate", h.widget_rect(npc.animate_button)),
        ] {
            let rect = rect.unwrap_or_else(|| panic!("NPC preview {name} visible"));
            assert!(
                rect.y >= npc_caption_bottom,
                "{width}: NPC preview {name} {rect:?} clears the caption band ({npc_caption_bottom})"
            );
        }
        assert!(
            editor.layout_violations(h.ui(), 4).is_empty(),
            "{width}: NPC preview layout violations: {:#?}",
            editor.layout_violations(h.ui(), 4)
        );

        m47_v1_close_all_docs(&mut h);
        let spell_key = m47_v1_sorted_keys(&project, "spells")
            .first()
            .cloned()
            .expect("a spell");
        let spell_doc = m47_v1_open_record(&mut h, "spells", &spell_key);
        let editor = w2_editor(&h, &spell_doc);
        let RecordPreview::Spell(spell) = editor.preview.clone().expect("spell preview") else {
            panic!("spell editor has a spell preview");
        };
        let spell_group = h.widget_rect(spell.group).expect("spell preview group");
        let spell_caption_bottom = spell_group.y + caption_height + 2;
        for (name, rect) in [
            ("viewport", h.widget_rect(spell.viewport)),
            ("play", h.widget_rect(spell.play_button)),
            ("loop", h.widget_rect(spell.loop_button)),
        ] {
            let rect = rect.unwrap_or_else(|| panic!("spell preview {name} visible"));
            assert!(
                rect.y >= spell_caption_bottom,
                "{width}: spell preview {name} {rect:?} clears the caption band ({spell_caption_bottom})"
            );
        }
        assert!(
            editor.layout_violations(h.ui(), 4).is_empty(),
            "{width}: spell preview layout violations: {:#?}",
            editor.layout_violations(h.ui(), 4)
        );

        // Inn header: the Record group fits its single header field and the
        // references panel content instead of reserving a tall empty block.
        m47_v1_close_all_docs(&mut h);
        let inn_key = u1_find_inn_with_map(&project)
            .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
            .expect("an inn");
        let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
        w2_settle_thumbs(&mut h);
        let editor = w2_editor(&h, &inn_doc);
        let group_rect = h
            .widget_rect(editor.record_group())
            .expect("inn Record group");
        let refs_rect = h
            .widget_rect(editor.references.panel)
            .expect("inn references panel");
        let header_violations = editor.layout_violations(h.ui(), 4);
        assert!(
            header_violations.is_empty(),
            "{width}: inn header layout violations: {header_violations:#?}"
        );
        assert!(
            refs_rect.x >= group_rect.x
                && refs_rect.right() <= group_rect.right()
                && refs_rect.y >= group_rect.y
                && refs_rect.bottom() <= group_rect.bottom(),
            "{width}: inn references stay inside the Record group: {refs_rect:?} in {group_rect:?}"
        );
        let rows_height: i32 = editor
            .references
            .row_kinds
            .iter()
            .map(|row| match row {
                crate::editor::record::ReferenceListRow::Heading(_) => 16,
                crate::editor::record::ReferenceListRow::Link(_) => 20,
            })
            .sum();
        let attach_extra = if editor.references.attach_button.is_some() {
            6
        } else {
            0
        };
        let expected_refs_height =
            if editor.references.links.is_empty() && editor.references.group_headings.is_empty() {
                35 + attach_extra
            } else {
                (17 + attach_extra + 2 + rows_height + 2).clamp(35, 121 + attach_extra)
            };
        assert!(
            refs_rect.height <= expected_refs_height,
            "{width}: inn references panel {} px fits its content ({expected_refs_height} px)",
            refs_rect.height
        );
        let fields_bottom = editor
            .header_cells()
            .iter()
            .filter_map(|cell| h.widget_rect(cell.label).map(|rect| rect.bottom()))
            .max()
            .unwrap_or(group_rect.y + 40);
        let used_bottom = fields_bottom.max(refs_rect.bottom());
        assert!(
            group_rect.bottom() - used_bottom <= 16,
            "{width}: inn Record group has no inert empty band: group {group_rect:?}, used bottom {used_bottom}"
        );
        assert!(
            group_rect.height <= 150,
            "{width}: inn Record header is compact: {group_rect:?}"
        );
    }
}

#[test]
fn w5_record_range_hints_use_tooltips_units_and_title_case_captions() {
    let Some((mut h, _temp, _hooks)) = open_project("w5-records-wording", 1024, 768) else {
        eprintln!(
            "skipping w5_record_range_hints_use_tooltips_units_and_title_case_captions: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();

    // Item: inline range text is hidden, exact bounds stay in tooltips and
    // the help strip, and the redundant "level" unit is dropped.
    let item_key = m47_v1_sorted_keys(&project, "items")
        .first()
        .cloned()
        .expect("an item");
    let item_doc = m47_v1_open_record(&mut h, "items", &item_key);
    w2_settle_thumbs(&mut h);
    select_doc_tab(&mut h, &item_doc, "General");
    let editor = w2_editor(&h, &item_doc);
    let level_path = FieldPath::new("level_requirement");
    let level_cell = w5_scalar_cell(&editor, &level_path).expect("level requirement cell");
    if let Some(range) = level_cell.range {
        assert!(
            !h.ui()[range].is_visible(),
            "range label is not shown inline"
        );
    }
    if let Some(unit) = level_cell.unit {
        assert!(
            !h.ui()[unit].is_visible(),
            "redundant level unit is not shown after Level requirement"
        );
    }
    let level_widget = match editor.fields.get(&level_path) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("level requirement spin: {other:?}"),
    };
    assert!(
        h.ui()[level_widget].hint().contains("Range 0\u{2013}253"),
        "level requirement tooltip keeps the range: {}",
        h.ui()[level_widget].hint()
    );
    focus_with_tab(&mut h, level_widget);
    let (title, body) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == item_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("item editor")
        .help_text();
    assert_eq!(title, "Level requirement");
    assert!(
        body.contains("Range 0\u{2013}253"),
        "help strip keeps the exact range: {body}"
    );
    // Every scalar range label in the editor stays hidden.
    let mut cells = editor.header_cells().to_vec();
    for tab in &editor.tab_layouts {
        for section in &tab.sections {
            for item in &section.items {
                if let crate::editor::record::TabItem::Scalar(cell) = item {
                    cells.push(cell.clone());
                }
            }
        }
    }
    for cell in cells {
        if let Some(range) = cell.range {
            assert!(
                !h.ui()[range].is_visible(),
                "{} range hint is out of the field row",
                cell.path.as_str()
            );
        }
    }

    // Inn: meaningful units stay (gold), while level is dropped; the map
    // controls use Title Case captions with the ellipsis glyph.
    m47_v1_close_all_docs(&mut h);
    let inn_key = u1_find_inn_with_map(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "inns").first().cloned())
        .expect("an inn");
    let inn_doc = m47_v1_open_record(&mut h, "inns", &inn_key);
    w2_settle_thumbs(&mut h);
    let editor = w2_editor(&h, &inn_doc);
    let sleep_cost = w5_scalar_cell(&editor, &FieldPath::new("sleep_cost")).expect("sleep cost");
    let unit = sleep_cost.unit.expect("sleep cost unit label");
    assert!(h.ui()[unit].is_visible(), "gold unit stays visible");
    assert_eq!(h.ui()[unit].caption(), "gold");
    let alternate_level =
        w5_scalar_cell(&editor, &FieldPath::new("alternate_spawn_level")).expect("alt level");
    if let Some(unit) = alternate_level.unit {
        assert!(
            !h.ui()[unit].is_visible(),
            "redundant level unit is hidden on the alternate spawn level"
        );
    }
    let spawn_map = w5_scalar_cell(&editor, &FieldPath::new("spawn_map")).expect("spawn map");
    let pick = spawn_map.coord_pick.expect("Pick on Map button");
    let link = spawn_map.action_link.expect("Show on Map link");
    assert_eq!(h.ui()[pick].caption(), "Pick on Map\u{2026}");
    assert_eq!(h.ui()[link].caption(), "Show on Map");
    assert!(h.ui()[link].hint() == "" || !h.ui()[link].hint().contains("#"));

    // NPC Drops: the simulate button is Title Case.
    m47_v1_close_all_docs(&mut h);
    let npc_key = u1_find_npc_with_drops_and_talk(&project)
        .or_else(|| npc_with_drops(&project))
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").first().cloned())
        .expect("an npc");
    let npc_doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    if m47_v1_select_tab(&mut h, &npc_doc, "Drops") {
        let simulate = h
            .widgets::<Button<Msg>>()
            .into_iter()
            .find(|button| {
                h.widget_rect(*button).is_some() && h.ui()[*button].caption() == "Simulate Drops"
            })
            .expect("Simulate Drops button");
        assert_eq!(h.ui()[simulate].caption(), "Simulate Drops");
    }
}

#[test]
#[ignore = "fb5 records feedback screenshots (writes PNGs to target/review; run with --ignored)"]
fn fb5_records_feedback_screenshots() {
    for (width, height) in [(1024, 768), (1920, 1080)] {
        let Some((mut h, _temp, _hooks)) =
            open_project(&format!("fb5-records-shots-{width}"), width, height)
        else {
            eprintln!("skipping fb5_records_feedback_screenshots: test data is missing");
            return;
        };
        let project = h.app().open.as_ref().expect("project").project.clone();
        let item_key = project
            .tables
            .get("items")
            .and_then(|items| {
                items
                    .iter()
                    .find_map(|(key, record)| {
                        let name = match record.get("name") {
                            Some(Value::Str(name)) => name.clone(),
                            _ => return None,
                        };
                        name.to_lowercase()
                            .contains("pole arm")
                            .then(|| key.clone())
                    })
                    .or_else(|| items.keys().next().cloned())
            })
            .expect("an item");
        m47_v1_close_all_docs(&mut h);
        m47_v1_open_record(&mut h, "items", &item_key);
        h.paint();
        save_app_screenshot(
            &mut h,
            &format!("fb5-records-item-preview-{width}x{height}.png"),
        );

        if let Some(npc_key) =
            npc_with_drops(&project).or_else(|| m46_find_monster_with_drops(&project))
        {
            m47_v1_close_all_docs(&mut h);
            let doc = m47_v1_open_record(&mut h, "npcs", &npc_key);
            select_doc_tab(&mut h, &doc, "Drops");
            if let Some(button) = h.widgets::<Button<Msg>>().into_iter().find(|button| {
                h.widget_rect(*button).is_some() && h.ui()[*button].caption() == "Simulate Drops"
            }) {
                h.click_widget(button);
                h.paint();
                h.paint();
            }
            save_app_screenshot(
                &mut h,
                &format!("fb5-records-npc-drops-simulated-{width}x{height}.png"),
            );
        }

        if let Some(quest_key) = project
            .quests
            .keys()
            .min_by(|a, b| a.as_str().cmp(b.as_str()))
            .cloned()
        {
            m47_v1_close_all_docs(&mut h);
            h.send(Msg::Document(DocumentMsg::Open(DocKey::Quest(quest_key))));
            h.paint();
            h.paint();
            save_app_screenshot(
                &mut h,
                &format!("fb5-records-quest-header-{width}x{height}.png"),
            );
        }
    }
}

fn r12_diff_in_rect(
    base: &bevel::testing::Screenshot,
    shot: &bevel::testing::Screenshot,
    rect: bevel::Rect,
) -> Option<(usize, bevel::Rect)> {
    let mut count = 0usize;
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for y in rect.y.max(0)..rect.bottom().min(shot.height as i32) {
        for x in rect.x.max(0)..rect.right().min(shot.width as i32) {
            let i = ((y as u32 * shot.width + x as u32) * 4) as usize;
            let j = ((y as u32 * base.width + x as u32) * 4) as usize;
            if shot.pixels[i..i + 4] != base.pixels[j..j + 4] {
                count += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    (count > 0).then(|| {
        (
            count,
            bevel::Rect::new(min_x, min_y, max_x - min_x + 1, max_y - min_y + 1),
        )
    })
}

fn r12_tree_rect(h: &Harness<App>) -> bevel::Rect {
    h.widget_rect(h.app().project_panel).expect("project panel")
}

fn r12_assert_tree_clear(
    h: &mut Harness<App>,
    base: &bevel::testing::Screenshot,
    rect: bevel::Rect,
    label: &str,
) {
    let shot = h.render();
    if let Some((count, bbox)) = r12_diff_in_rect(base, &shot, rect) {
        panic!("{label}: {count} pixels outside the document changed inside {bbox:?}");
    }
}

#[test]
fn r12_record_editors_keep_pixels_outside_the_document_unchanged() {
    let Some((mut h, _temp, _hooks)) = open_project("r12-line-guard", 1024, 768) else {
        eprintln!(
            "skipping r12_record_editors_keep_pixels_outside_the_document_unchanged: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    m47_v1_close_all_docs(&mut h);
    settle(&mut h);
    let tree_rect = r12_tree_rect(&h);
    let base = h.render();
    let tables: Vec<String> = project.tables.keys().cloned().collect();

    // Every record kind and each of its tabs, for the first, a middle and the
    // last record: no pixel of the project tree may change when one is open.
    for table in &tables {
        let keys = m47_v1_sorted_keys(&project, table);
        if keys.is_empty() {
            continue;
        }
        let mut picks = vec![keys[0].clone()];
        if keys.len() > 2 {
            picks.push(keys[keys.len() / 2].clone());
        }
        if keys.len() > 1 {
            picks.push(keys[keys.len() - 1].clone());
        }
        picks.dedup();
        for key in picks {
            let doc = DocKey::Record {
                table: table.clone(),
                key: key.clone(),
            };
            m47_v1_close_all_docs(&mut h);
            settle(&mut h);
            m47_v1_open_record(&mut h, table, &key);
            let caps = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .map(|editor| editor.tab_captions())
                .unwrap_or_default();
            for cap in caps.into_iter().chain(std::iter::once(String::new())) {
                if !cap.is_empty() && !m47_v1_select_tab(&mut h, &doc, &cap) {
                    continue;
                }
                settle(&mut h);
                let label = format!("{table}/{key} tab {cap:?}", key = key.as_str());
                r12_assert_tree_clear(&mut h, &base, tree_rect, &label);
            }
        }
    }

    // Interactions in a generated record editor: scrolling, hovering and
    // focusing a field, and collapsing the help strip.
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");
    let doc = m47_v1_open_record(&mut h, "items", &item_key);
    settle(&mut h);
    let idx = doc_index(&h, &doc);
    let root = h.app().documents[idx]
        .editor
        .as_ref()
        .expect("item editor")
        .root;
    let root_rect = h.widget_rect(root).expect("editor root visible");
    let center = Point::new(
        root_rect.x + root_rect.width / 2,
        root_rect.y + root_rect.height / 2,
    );
    h.wheel(center, -8);
    settle(&mut h);
    r12_assert_tree_clear(&mut h, &base, tree_rect, "item scrolled");
    h.pointer_move(center);
    settle(&mut h);
    r12_assert_tree_clear(&mut h, &base, tree_rect, "item hovered");
    h.click(center);
    settle(&mut h);
    r12_assert_tree_clear(&mut h, &base, tree_rect, "item clicked");
    let help_toggle = h.app().documents[idx]
        .editor
        .as_ref()
        .expect("item editor")
        .help_toggle;
    if let Some(toggle) = h.widget_rect(help_toggle) {
        let at = Point::new(toggle.x + toggle.width / 2, toggle.y + toggle.height / 2);
        h.click(at);
        settle(&mut h);
        r12_assert_tree_clear(&mut h, &base, tree_rect, "help collapsed");
        h.click(at);
        settle(&mut h);
        r12_assert_tree_clear(&mut h, &base, tree_rect, "help expanded");
    }

    // The class Stat Curve tab draws horizontal grid lines. With the project
    // tree slid out over the document the tree flyout must still stay clear.
    let host = h.app().dock;
    let host_rect = h.widget_rect(host).expect("dock host");
    let panel = h.app().project_panel;
    assert!(h.ui().set_panel_auto_hidden(panel, true));
    settle(&mut h);
    let tab = h.ui()[host]
        .auto_hide_rect("project")
        .expect("project auto-hide tab");
    let tab_point = Point::new(
        host_rect.x + tab.x + tab.width / 2,
        host_rect.y + tab.y + tab.height / 2,
    );
    h.click(tab_point);
    settle(&mut h);
    assert!(h.ui()[host].is_flyout_open("project"));
    let flyout = h.ui()[host]
        .flyout_rect()
        .expect("project flyout rect")
        .translate(host_rect.origin());
    let flyout_base = h.render();
    let class_key = m47_v1_sorted_keys(&project, "classes")
        .into_iter()
        .next()
        .expect("a class");
    let class_doc = m47_v1_open_record(&mut h, "classes", &class_key);
    m47_v1_select_tab(&mut h, &class_doc, "Stat Curve");
    if !h.ui()[host].is_flyout_open("project") {
        h.click(tab_point);
        settle(&mut h);
    }
    assert!(h.ui()[host].is_flyout_open("project"));
    settle(&mut h);
    r12_assert_tree_clear(&mut h, &flyout_base, flyout, "stat curve over tree flyout");
}

fn r12_overlap(a: bevel::Rect, b: bevel::Rect) -> bevel::Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    bevel::Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

#[test]
fn r12_tree_flyout_matches_with_problems_shown_and_hidden() {
    let Some((mut h, _temp, _hooks)) = open_project("r12-line-flyout", 1024, 768) else {
        eprintln!(
            "skipping r12_tree_flyout_matches_with_problems_shown_and_hidden: test data is missing"
        );
        return;
    };
    let project = h.app().open.as_ref().expect("project").project.clone();
    let npc_key = u1_find_npc_with_drops_and_talk(&project)
        .or_else(|| m47_v1_sorted_keys(&project, "npcs").into_iter().next())
        .expect("an npc");
    m47_v1_close_all_docs(&mut h);
    m47_v1_open_record(&mut h, "npcs", &npc_key);
    w2_settle_thumbs(&mut h);
    settle(&mut h);

    // Slide the project tree out over the open record by hovering its auto-hide tab.
    let host = h.app().dock;
    let project_panel = h.app().project_panel;
    assert!(h.ui().set_panel_auto_hidden(project_panel, true));
    settle(&mut h);
    let host_rect = h.widget_rect(host).expect("dock host");
    let tab = h.ui()[host]
        .auto_hide_rect("project")
        .expect("project auto-hide tab");
    let tab_point = Point::new(
        host_rect.x + tab.x + tab.width / 2,
        host_rect.y + tab.y + tab.height / 2,
    );
    h.pointer_move(Point::new(1, 1));
    h.pointer_move(tab_point);
    h.run_timers();
    settle(&mut h);
    assert!(h.ui()[host].is_flyout_open("project"));
    let shown_rect = h
        .widget_rect(project_panel)
        .expect("tree panel with Problems");
    let shown = h.render();

    // Hide the bottom dock (Problems and the panels sharing its tab group). The tree flyout
    // keeps its pixels; only its bottom rows may grow into the freed height.
    for panel in [
        h.app().problems_panel,
        h.app().output_panel,
        h.app().find_panel,
        h.app().git_panel,
    ] {
        h.ui().close_panel(panel);
    }
    settle(&mut h);
    if !h.ui()[host].is_flyout_open("project") {
        let tab = h.ui()[host]
            .auto_hide_rect("project")
            .expect("project auto-hide tab");
        h.pointer_move(Point::new(1, 1));
        h.pointer_move(Point::new(
            host_rect.x + tab.x + tab.width / 2,
            host_rect.y + tab.y + tab.height / 2,
        ));
        h.run_timers();
        settle(&mut h);
    }
    assert!(h.ui()[host].is_flyout_open("project"));
    let hidden_rect = h
        .widget_rect(project_panel)
        .expect("tree panel without Problems");
    let hidden = h.render();

    let overlap = r12_overlap(shown_rect, hidden_rect);
    assert!(
        !overlap.is_empty(),
        "the tree flyout has a common area: {shown_rect:?}, {hidden_rect:?}"
    );
    if let Some((count, bbox)) = r12_diff_in_rect(&shown, &hidden, overlap) {
        panic!(
            "the tree flyout changed in {count} pixels inside {bbox:?} when Problems was hidden ({shown_rect:?} vs {hidden_rect:?})"
        );
    }
}
