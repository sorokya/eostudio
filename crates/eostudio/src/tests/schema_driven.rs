use super::harness::*;

#[test]
fn m46_r1_unmodified_old_schema_upgrades_on_load() {
    let temp = TempDir::new("m46-r1-upgrade");
    for (preset, old, current) in [
        (
            "0.3.x",
            include_str!("../../../eostudio-core/presets/legacy/0.3.x/npcs.toml"),
            include_str!("../../../eostudio-core/presets/0.3.x/npcs.toml"),
        ),
        (
            "0.0.28",
            include_str!("../../../eostudio-core/presets/legacy/0.0.28/npcs.toml"),
            include_str!("../../../eostudio-core/presets/0.0.28/npcs.toml"),
        ),
    ] {
        let project_dir = temp.path.join(preset);
        fs::create_dir_all(&project_dir).expect("create temp project directory");
        let root = project_dir.to_string_lossy().into_owned();
        let mut project = Project::from_preset(preset, "Upgrade", preset).expect("preset");
        project.save(&NativeFs, &root).expect("save project");
        fs::write(project_dir.join("schema/npcs.toml"), old).expect("install old schema");
        let loaded = Project::load(&NativeFs, &root).expect("load project");
        assert!(
            loaded
                .load_notes
                .iter()
                .any(|note| note.contains("Upgraded unmodified schema/npcs.toml")),
            "{preset} load notes: {:?}",
            loaded.load_notes
        );
        assert_eq!(loaded.schema_files["npcs"], current.as_bytes());
        assert!(
            loaded.is_dirty(),
            "the upgraded schema is saved on next save"
        );
        let mut loaded = loaded;
        loaded
            .save(&NativeFs, &root)
            .expect("save upgraded project");
        assert_eq!(
            fs::read(project_dir.join("schema/npcs.toml")).expect("read schema"),
            current.as_bytes()
        );

        // A user-edited schema copy is authoritative and must not be replaced.
        let custom = old.replace("label = \"Boss\"", "label = \"My Boss\"");
        fs::write(project_dir.join("schema/npcs.toml"), &custom).expect("write custom schema");
        let loaded = Project::load(&NativeFs, &root).expect("load customized project");
        assert!(
            !loaded
                .load_notes
                .iter()
                .any(|note| note.contains("Upgraded")),
            "{preset} load notes: {:?}",
            loaded.load_notes
        );
        assert_eq!(loaded.schema_files["npcs"], custom.as_bytes());
        assert_eq!(
            loaded
                .schema("npcs")
                .and_then(|schema| schema.field("boss"))
                .and_then(|field| field.hints.label.as_deref()),
            Some("My Boss")
        );
    }
}

#[test]
fn m47_u1_unmodified_old_schema_upgrades_on_load() {
    let temp = TempDir::new("m47-u1-upgrade");
    for preset in ["0.3.x", "0.0.28"] {
        let cases: Vec<(&str, &str, &str)> = match preset {
            "0.3.x" => vec![
                (
                    "items",
                    include_str!("../../../eostudio-core/presets/legacy/0.3.x/m46/items.toml"),
                    include_str!("../../../eostudio-core/presets/0.3.x/items.toml"),
                ),
                (
                    "npcs",
                    include_str!("../../../eostudio-core/presets/legacy/0.3.x/m46/npcs.toml"),
                    include_str!("../../../eostudio-core/presets/0.3.x/npcs.toml"),
                ),
                (
                    "spells",
                    include_str!("../../../eostudio-core/presets/legacy/0.3.x/m46/spells.toml"),
                    include_str!("../../../eostudio-core/presets/0.3.x/spells.toml"),
                ),
                (
                    "classes",
                    include_str!("../../../eostudio-core/presets/legacy/0.3.x/m46/classes.toml"),
                    include_str!("../../../eostudio-core/presets/0.3.x/classes.toml"),
                ),
                (
                    "inns",
                    include_str!("../../../eostudio-core/presets/legacy/0.3.x/m46/inns.toml"),
                    include_str!("../../../eostudio-core/presets/0.3.x/inns.toml"),
                ),
                (
                    "skill_masters",
                    include_str!(
                        "../../../eostudio-core/presets/legacy/0.3.x/m46/skill_masters.toml"
                    ),
                    include_str!("../../../eostudio-core/presets/0.3.x/skill_masters.toml"),
                ),
            ],
            _ => vec![
                (
                    "items",
                    include_str!("../../../eostudio-core/presets/legacy/0.0.28/m46/items.toml"),
                    include_str!("../../../eostudio-core/presets/0.0.28/items.toml"),
                ),
                (
                    "npcs",
                    include_str!("../../../eostudio-core/presets/legacy/0.0.28/m46/npcs.toml"),
                    include_str!("../../../eostudio-core/presets/0.0.28/npcs.toml"),
                ),
                (
                    "spells",
                    include_str!("../../../eostudio-core/presets/legacy/0.0.28/m46/spells.toml"),
                    include_str!("../../../eostudio-core/presets/0.0.28/spells.toml"),
                ),
                (
                    "classes",
                    include_str!("../../../eostudio-core/presets/legacy/0.0.28/m46/classes.toml"),
                    include_str!("../../../eostudio-core/presets/0.0.28/classes.toml"),
                ),
                (
                    "inns",
                    include_str!("../../../eostudio-core/presets/legacy/0.0.28/m46/inns.toml"),
                    include_str!("../../../eostudio-core/presets/0.0.28/inns.toml"),
                ),
                (
                    "skill_masters",
                    include_str!(
                        "../../../eostudio-core/presets/legacy/0.0.28/m46/skill_masters.toml"
                    ),
                    include_str!("../../../eostudio-core/presets/0.0.28/skill_masters.toml"),
                ),
            ],
        };
        for (table, old, current) in cases {
            let project_dir = temp.path.join(format!("{preset}-{table}"));
            fs::create_dir_all(&project_dir).expect("create temp project directory");
            let root = project_dir.to_string_lossy().into_owned();
            let mut project = Project::from_preset(preset, "Upgrade", preset).expect("preset");
            project.save(&NativeFs, &root).expect("save project");
            let schema_path = project_dir.join(format!("schema/{table}.toml"));
            fs::write(&schema_path, old).expect("install old schema");
            let loaded = Project::load(&NativeFs, &root).expect("load project");
            assert!(
                loaded
                    .load_notes
                    .iter()
                    .any(|note| note.contains(&format!("Upgraded unmodified schema/{table}.toml"))),
                "{preset} {table} load notes: {:?}",
                loaded.load_notes
            );
            assert_eq!(loaded.schema_files[table], current.as_bytes());
            assert!(loaded.is_dirty(), "upgraded schema is saved on next save");
            // A user-edited copy is authoritative and must not be replaced.
            let custom = old.replacen("max_length = 252", "max_length = 251", 1);
            assert_ne!(custom, old);
            fs::write(&schema_path, &custom).expect("write custom schema");
            let loaded = Project::load(&NativeFs, &root).expect("load customized project");
            if table == "skill_masters" {
                // M4.7 Q1: an edited copy keeps the user's edits but its
                // pre-M4.7 INT/WIS vanilla layout order is fixed.
                let text = std::str::from_utf8(&loaded.schema_files[table]).expect("schema text");
                assert!(text.contains("max_length = 251"), "user edit kept");
                assert_ne!(loaded.schema_files[table], current.as_bytes());
                continue;
            }
            assert!(
                !loaded
                    .load_notes
                    .iter()
                    .any(|note| note.contains("Upgraded")),
                "{preset} {table} custom copy must not upgrade: {:?}",
                loaded.load_notes
            );
            assert_eq!(loaded.schema_files[table], custom.as_bytes());
        }
    }
}

// ---------------------------------------------------------------------------
// M4.8 B1: references in the Record panel, encoding ranges
// ---------------------------------------------------------------------------

#[test]
fn m48_b1_references_in_record_panel_and_encoding_ranges() {
    use crate::editor::record::{FieldBinding, format_range_bound};

    assert_eq!(format_range_bound(0), "0");
    assert_eq!(format_range_bound(64_008), "64,008");
    assert_eq!(format_range_bound(16_194_276), "16,194,276");
    assert_eq!(format_range_bound(4_097_152_080), "4,097,152,080");
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_b1: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_b1: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-b1");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial);
    let class_key = m47_v1_sorted_keys(&initial, "classes")
        .into_iter()
        .next()
        .expect("a class");
    let (shop_key, _) = u1_find_shop_with_trades_and_crafts(&initial)
        .or_else(|| {
            initial.tables.get("shops").and_then(|shops| {
                shops
                    .iter()
                    .find(|(_, record)| {
                        matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                    })
                    .map(|(key, _)| (key.clone(), 0))
            })
        })
        .expect("a shop with crafts");
    let inn_key = u1_find_inn_with_map(&initial).expect("an inn with a map");
    let fallback_spell_key = initial
        .tables
        .get("spells")
        .and_then(|spells| spells.keys().next().cloned())
        .expect("a spell");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();

    let (project, refs, source) = {
        let open = h.app().open.as_ref().expect("open project");
        (
            open.project.clone(),
            open.refs.clone(),
            h.app().bitmaps.clone().expect("bitmap source"),
        )
    };
    let spell_key = scan_spell_with_effect(&project, &source).unwrap_or(fallback_spell_key);

    // Pick an NPC with a few references for the General screenshot and the NPC
    // with the most references for the scrolling-list screenshot.
    let npc_keys = m47_v1_sorted_keys(&project, "npcs");
    let npc_refs: Vec<(usize, Key)> = npc_keys
        .iter()
        .map(|key| (refs.count_refs_to("npcs", key), key.clone()))
        .collect();
    let many_npc = npc_refs
        .iter()
        .max_by_key(|(count, _)| *count)
        .cloned()
        .expect("an NPC");
    let npc_key = npc_refs
        .iter()
        .filter(|(count, _)| (1..=4).contains(count))
        .max_by_key(|(count, _)| *count)
        .or_else(|| {
            npc_refs
                .iter()
                .filter(|(count, _)| *count > 0)
                .min_by_key(|(count, _)| *count)
        })
        .cloned()
        .unwrap_or_else(|| many_npc.clone())
        .1;
    assert!(
        many_npc.0 > 4,
        "test data has an NPC with a scrolling reference list: {many_npc:?}"
    );

    // 1. Item General at 1600x900: dim encoding ranges + string max length.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &item_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &item_doc, "item General 1600");
    {
        let editor = w2_editor(&h, &item_doc);
        let name_range = editor
            .range_label(&FieldPath::new("name"))
            .expect("name max");
        assert_eq!(h.ui()[name_range].caption(), "max 252");
        let Some(FieldBinding::Str { widget }) = editor.fields.get(&FieldPath::new("name")) else {
            panic!("item name is a string edit");
        };
        assert!(
            h.ui()[*widget].hint_text().contains("Max length 252"),
            "name tooltip has max length: {}",
            h.ui()[*widget].hint_text()
        );
        assert!(
            editor.range_label(&FieldPath::new("graphic_id")).is_none(),
            "graphic fields keep the range in the tooltip only"
        );
        let Some(FieldBinding::IntSpin { widget }) =
            editor.fields.get(&FieldPath::new("graphic_id"))
        else {
            panic!("item graphic is a spin edit");
        };
        assert!(
            h.ui()[*widget]
                .hint_text()
                .contains("Range 0\u{2013}64,008"),
            "graphic tooltip has the range: {}",
            h.ui()[*widget].hint_text()
        );
        assert!(
            editor.range_label(&FieldPath::new("spec1")).is_none(),
            "doll graphic field keeps the range in the tooltip only"
        );
        let Some(FieldBinding::IntSpin { widget }) = editor.fields.get(&FieldPath::new("spec1"))
        else {
            panic!("item spec1 is a spin edit");
        };
        assert!(
            h.ui()[*widget]
                .hint_text()
                .contains("Range 0\u{2013}16,194,276"),
            "spec1 tooltip keeps the full range: {}",
            h.ui()[*widget].hint_text()
        );
        let level_range = editor
            .range_label(&FieldPath::new("level_requirement"))
            .expect("level requirement range");
        assert_eq!(h.ui()[level_range].caption(), "0\u{2013}253");
        let Some(FieldBinding::IntSpin { widget }) =
            editor.fields.get(&FieldPath::new("level_requirement"))
        else {
            panic!("level requirement spin edit");
        };
        assert!(
            h.ui()[*widget].hint_text().contains("Range 0\u{2013}253"),
            "level requirement tooltip has the range: {}",
            h.ui()[*widget].hint_text()
        );
        assert!(!editor.references.links.is_empty(), "item has references");
        let list_rect = h
            .widget_rect(editor.references.scroll)
            .expect("item references list");
        let group_rect = h
            .widget_rect(editor.record_group())
            .expect("item Record group");
        assert!(
            list_rect.x >= group_rect.x
                && list_rect.right() <= group_rect.right()
                && list_rect.bottom() <= group_rect.bottom(),
            "item references list fits in the Record panel: {list_rect:?} in {group_rect:?}"
        );
    }
    save_app_screenshot(&mut h, "m48-b-item-general.png");

    // 2. NPC General with its references list at 1600x900.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &npc_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &npc_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &npc_doc, "NPC General 1600");
    {
        let editor = w2_editor(&h, &npc_doc);
        assert!(
            !editor.references.links.is_empty(),
            "NPC General has references listed"
        );
        assert!(h.ui()[editor.references.scroll].is_visible());
        assert!(!h.ui()[editor.references.empty].is_visible());
        assert!(
            h.ui()[editor.references.heading]
                .caption()
                .starts_with("Referenced by ("),
            "heading: {}",
            h.ui()[editor.references.heading].caption()
        );
    }
    save_app_screenshot(&mut h, "m48-b-npc-general.png");

    // 3. Spell General at 1600x900.
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key,
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &spell_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &spell_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &spell_doc, "spell General 1600");
    save_app_screenshot(&mut h, "m48-b-spell-general.png");

    // 4. Class, 5. Inn and 6. Shop General at 1600x900.
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key,
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(class_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &class_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &class_doc, "class 1600");
    save_app_screenshot(&mut h, "m48-b-class.png");

    let inn_doc = DocKey::Record {
        table: "inns".to_owned(),
        key: inn_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &inn_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &inn_doc, "inn 1600");
    {
        let editor = w2_editor(&h, &inn_doc);
        assert_eq!(
            editor.references.links.len(),
            0,
            "Wanderer has no references"
        );
        assert!(h.ui()[editor.references.empty].is_visible());
        assert_eq!(h.ui()[editor.references.empty].caption(), "Not referenced");
        assert!(!h.ui()[editor.references.scroll].is_visible());
    }
    save_app_screenshot(&mut h, "m48-b-inn.png");

    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &shop_doc, "Trades");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &shop_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &shop_doc, "shop Trades 1600");
    save_app_screenshot(&mut h, "m48-b-shop-trades.png");

    // 7. A record with many references: the list scrolls and a link opens the
    // referencing record or map.
    let many_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: many_npc.1.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(many_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &many_doc, "General");
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &many_doc);
    let _ = h.render();
    assert_editor_audits(&mut h, &many_doc, "many references 1600");
    let (references_scroll, first_link, reference_count) = {
        let editor = w2_editor(&h, &many_doc);
        // Grouping aggregates spawn rows per map and tile, so the displayed
        // row count can be lower than the raw RefIndex site count.
        assert!(!editor.references.links.is_empty());
        assert!(editor.references.links.len() <= many_npc.0);
        assert!(
            h.ui()[editor.references.heading]
                .caption()
                .contains(&format!("({})", editor.references.links.len())),
            "heading count: {}",
            h.ui()[editor.references.heading].caption()
        );
        let first_link = *editor.references.links.first().expect("a reference link");
        (
            editor.references.scroll,
            first_link,
            editor.references.links.len(),
        )
    };
    assert!(reference_count > 4, "list has more than four references");
    save_app_screenshot(&mut h, "m48-b-many-references.png");
    h.ui()[references_scroll].scroll_to(Point::new(0, 1000));
    let _ = h.render();
    assert!(
        h.ui()[references_scroll].position().y > 0,
        "many-reference list scrolls vertically"
    );
    h.ui()[references_scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    let before = h.app().documents.len();
    h.click_widget(first_link);
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app().documents.len() > before,
        "clicking a reference link opens the referencing record or map"
    );

    // 8. 900x700: item and NPC General screenshots plus audits for all six
    // record editors.
    drop(h);
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "small project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    small.ui().set_form_size(small_form, 900, 700);
    let _ = small.render();
    let _ = small.render();
    let all_docs = [
        ("item", item_doc.clone()),
        ("npc", npc_doc.clone()),
        ("spell", spell_doc.clone()),
        ("class", class_doc.clone()),
        ("inn", inn_doc.clone()),
        ("shop", shop_doc.clone()),
    ];
    for (label, doc) in &all_docs {
        w2_close_all(&mut small);
        small.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = small.render();
        let _ = small.render();
        if w2_editor(&small, doc)
            .tab_captions()
            .iter()
            .any(|caption| caption == "General")
        {
            select_doc_tab(&mut small, doc, "General");
        }
        w2_settle_thumbs(&mut small);
        w2_scroll_top(&mut small, doc);
        let _ = small.render();
        let editor = w2_editor(&small, doc);
        let violations = editor.layout_violations(small.ui(), 4);
        assert!(
            violations.is_empty(),
            "900 {label}: layout violations: {violations:#?}"
        );
        let readability = editor.readability_violations(small.ui(), 120);
        assert!(
            readability.is_empty(),
            "900 {label}: readability violations: {readability:#?}"
        );
        match *label {
            "item" => save_app_screenshot(&mut small, "m48-b-item-900.png"),
            "npc" => save_app_screenshot(&mut small, "m48-b-npc-900.png"),
            _ => {}
        }
    }
    drop(small);
}

// ---------------------------------------------------------------------------
// M4.8 B2: type-aware fields, cases, group help, equipment gender
// ---------------------------------------------------------------------------

#[test]
fn m48_b2_type_aware_fields_group_help_and_equipment_gender() {
    use crate::editor::preview::RecordPreview;
    use crate::editor::record::FieldBinding;
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_b2: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_b2: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-b2");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);

    let find_item = |variant: &str| -> Option<Key> {
        m47_v1_sorted_keys(&initial, "items")
            .into_iter()
            .find(|key| {
                let record = &initial.tables["items"][key];
                matches!(record.get("type"), Some(Value::Enum(name)) if name == variant)
            })
    };
    let teleport_key = m47_v1_sorted_keys(&initial, "items")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["items"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Teleport")
                && matches!(record.get("spec1"), Some(Value::Int(id)) if *id > 0)
        })
        .or_else(|| find_item("Teleport"))
        .expect("a Teleport item");
    let (armor_key, _armor_name, _armor_value) =
        g2_find_item_with_type(&initial, "Armor").expect("an armor item");
    let (weapon_key, _weapon_name, _weapon_value) =
        g2_find_item_with_type(&initial, "Weapon").expect("a weapon item");
    let has_drops = |key: &Key| {
        initial
            .attached
            .get("drops")
            .and_then(|owners| owners.get(key))
            .and_then(|records| records.first())
            .and_then(|record| record.get("drops"))
            .is_some_and(|value| matches!(value, Value::List(rows) if !rows.is_empty()))
    };
    let quest_npc = m47_v1_sorted_keys(&initial, "npcs")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["npcs"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Quest")
                && has_drops(key)
                && match record.get("behavior_id") {
                    Some(Value::Ref(RefValue::Key(target))) => initial.quests.contains_key(target),
                    Some(Value::Int(0)) => true,
                    _ => false,
                }
        })
        .or_else(|| m47_v1_find_npc_by_type(&initial, "Quest"))
        .expect("a Quest NPC");
    let passive_npc = m47_v1_find_npc_by_type(&initial, "Passive").expect("a Passive NPC");
    let shop_npc = m47_v1_sorted_keys(&initial, "npcs")
        .into_iter()
        .find(|key| {
            let record = &initial.tables["npcs"][key];
            matches!(record.get("type"), Some(Value::Enum(name)) if name == "Shop")
                && matches!(
                    record.get("behavior_id"),
                    Some(Value::Ref(RefValue::Key(_)))
                )
        })
        .or_else(|| m47_v1_find_npc_by_type(&initial, "Shop"))
        .expect("a Shop NPC");
    let class_key = m47_v1_sorted_keys(&initial, "classes")
        .into_iter()
        .next()
        .expect("a class");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1600, 900);
    let _ = h.render();
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open project").project.clone();

    let item_type_row = |variant: &str| -> usize {
        project
            .schema("items")
            .and_then(|schema| schema.enum_def("ItemType"))
            .and_then(|definition| {
                definition
                    .values
                    .keys()
                    .position(|candidate| candidate == variant)
            })
            .unwrap_or_else(|| panic!("ItemType has {variant}"))
    };
    let close_all_discard = |h: &mut Harness<App>| {
        for _ in 0..32 {
            h.send(Msg::Document(DocumentMsg::CloseAll));
            let _ = h.render();
            if h.app().documents.is_empty() {
                break;
            }
            if h.app().pending_close.is_some() {
                h.press_key(InputKey::Char('n'), Modifiers::NONE);
                let _ = h.render();
            } else {
                break;
            }
        }
        let _ = h.render();
    };
    let open_general = |h: &mut Harness<App>, table: &str, key: &Key| -> DocKey {
        let doc = DocKey::Record {
            table: table.to_owned(),
            key: key.clone(),
        };
        close_all_discard(h);
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = w2_editor(h, &doc);
        if editor
            .tab_captions()
            .iter()
            .any(|caption| caption == "General")
        {
            select_doc_tab(h, &doc, "General");
        }
        w2_settle_thumbs(h);
        w2_scroll_top(h, &doc);
        let _ = h.render();
        doc
    };

    // 1. Item Teleport scroll: case labels/pickers, disabled fields and disabled Stats tab.
    let teleport_doc = open_general(&mut h, "items", &teleport_key);
    assert_editor_audits(&mut h, &teleport_doc, "Teleport General 1600");
    {
        let editor = w2_editor(&h, &teleport_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec1"))
                .map(|meta| meta.label.as_str()),
            Some("Map")
        );
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec2"))
                .map(|meta| meta.label.as_str()),
            Some("X")
        );
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec3"))
                .map(|meta| meta.label.as_str()),
            Some("Y")
        );
        let spec1 = editor
            .fields
            .get(&FieldPath::new("spec1"))
            .expect("spec1 binding");
        let FieldBinding::Ref { field } = spec1 else {
            panic!("Teleport spec1 is a map ref: {spec1:?}");
        };
        assert_eq!(field.current_table().as_deref(), Some("maps"));
        assert!(
            !h.ui()[editor.gfx_picker_buttons[&FieldPath::new("spec1")]].is_visible(),
            "Teleport spec1 does not show the equipment graphic picker"
        );
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec2")),
            Some(FieldBinding::IntSpin { .. })
        ));
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec3")),
            Some(FieldBinding::IntSpin { .. })
        ));
        assert!(
            editor.range_label(&FieldPath::new("graphic_id")).is_none(),
            "graphic field shows its range in the tooltip only"
        );
        assert!(
            editor.range_label(&FieldPath::new("spec1")).is_none(),
            "Teleport map ref has no range label"
        );
        assert!(editor.range_label(&FieldPath::new("type")).is_none());
        // A field that does not apply is disabled/greyed but kept.
        let element_path = FieldPath::new("element");
        let element_widget = match editor.fields.get(&element_path) {
            Some(FieldBinding::Enum { widget, .. }) => *widget,
            other => panic!("element enum: {other:?}"),
        };
        assert!(
            !h.ui()[element_widget].is_enabled(),
            "element is disabled for Teleport items"
        );
        let stats = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Stats")
            .expect("Stats tab");
        assert!(!stats.enabled.get(), "Stats tab is disabled for Teleport");
        assert!(
            h.ui()[stats.sheet.expect("Stats sheet")]
                .hint_text()
                .contains("Not used by Teleport items"),
            "Stats tab tooltip: {}",
            h.ui()[stats.sheet.expect("Stats sheet")].hint_text()
        );
        assert!(
            stats.sections.iter().any(|section| section.collapsed.get()
                && h.ui()[section.collapsed_label]
                    .caption()
                    .contains("Not used by Teleport items")),
            "Stats sections collapse to the not-used line"
        );
        // Clicking a disabled tab does not switch.
        let stats_index = editor
            .tab_layouts
            .iter()
            .position(|tab| tab.caption == "Stats")
            .expect("Stats index");
        h.send(Msg::Editor(EditorMsg::TabSelected {
            doc: teleport_doc.clone(),
            index: stats_index,
        }));
        let _ = h.render();
        assert_eq!(w2_editor(&h, &teleport_doc).active_tab_caption(), "General");
    }
    save_app_screenshot(&mut h, "m48-b2-item-teleport-general.png");
    // The case ref picker lists maps and writes the numeric id back.
    h.send(Msg::Ref(RefMsg::OpenPicker {
        doc: teleport_doc.clone(),
        path: FieldPath::new("spec1"),
        filter: None,
    }));
    let _ = h.render();
    let map_entries = {
        let pick = h.app().ref_ui.picker.pick_list();
        assert!(h.ui()[pick].is_open(), "teleport map picker opens");
        h.app()
            .ref_ui
            .picker
            .entries()
            .expect("map picker entries")
            .len()
    };
    assert_eq!(map_entries, project.map_documents.len() + 1);
    let spec1_before = edit::value_at(
        &project,
        &RecordRef::new("items", teleport_key.clone()),
        &FieldPath::new("spec1"),
    )
    .expect("spec1 value");
    if map_entries > 2 {
        h.send(Msg::Ref(RefMsg::Picked(map_entries - 1)));
        let _ = h.render();
        let spec1_after = edit::value_at(
            h.app().open.as_ref().unwrap().project.as_ref(),
            &RecordRef::new("items", teleport_key.clone()),
            &FieldPath::new("spec1"),
        )
        .expect("spec1 after pick");
        assert!(
            matches!(spec1_after, Value::Int(_)),
            "case ref picker keeps the numeric id: {spec1_after:?}"
        );
        if spec1_after != spec1_before {
            h.send(Msg::Menu(MenuMsg::Undo));
            let _ = h.render();
            let _ = h.render();
        }
    } else {
        h.send(Msg::Ref(RefMsg::Cancelled));
        let _ = h.render();
    }
    // Live type change updates cases, applies and labels, and undo restores them.
    h.send(Msg::Editor(EditorMsg::Enum {
        doc: teleport_doc.clone(),
        path: FieldPath::new("type"),
        row: item_type_row("Armor"),
    }));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &teleport_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec1"))
                .map(|meta| meta.label.as_str()),
            Some("Doll graphic")
        );
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec2"))
                .map(|meta| meta.label.as_str()),
            Some("Gender")
        );
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec1")),
            Some(FieldBinding::IntSpin { .. })
        ));
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec2")),
            Some(FieldBinding::Choice { .. })
        ));
        let stats = editor
            .tab_layouts
            .iter()
            .find(|tab| tab.caption == "Stats")
            .expect("Stats tab");
        assert!(stats.enabled.get(), "Stats tab becomes enabled for Armor");
    }
    assert_editor_audits(&mut h, &teleport_doc, "Armor after live switch");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &teleport_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec1"))
                .map(|meta| meta.label.as_str()),
            Some("Map")
        );
        assert!(matches!(
            editor.fields.get(&FieldPath::new("spec1")),
            Some(FieldBinding::Ref { .. })
        ));
    }

    // 2. Armor: Gender choice, female thumbnail and preview, switching live.
    let armor_doc = open_general(&mut h, "items", &armor_key);
    h.send(Msg::Editor(EditorMsg::Int {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 0,
    }));
    let _ = h.render();
    let _ = h.render();
    assert_editor_audits(&mut h, &armor_doc, "Armor 1600");
    {
        let editor = w2_editor(&h, &armor_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("spec2"))
                .map(|meta| meta.label.as_str()),
            Some("Gender")
        );
        let gender = editor
            .fields
            .get(&FieldPath::new("spec2"))
            .expect("spec2 binding");
        let FieldBinding::Choice { labels, .. } = gender else {
            panic!("Armor spec2 is a Gender choice: {gender:?}");
        };
        assert_eq!(labels, &["Female".to_owned(), "Male".to_owned()]);
        assert!(
            editor.range_label(&FieldPath::new("spec2")).is_none(),
            "choice drops the numeric range label"
        );
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(h.ui()[spec1_button].is_visible());
        assert!(
            h.ui()[spec1_button].hint_text().contains("Female Armor"),
            "female armor thumbnail/tooltip: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 14),
            "female armor preview draws the female armor library"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-item-armor.png");

    // Open the picker for female armor: female library only.
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("armor picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "armor picker has entries");
        assert!(
            files
                .iter()
                .all(|(_, file, pair)| file == "gfx014" && pair.is_none()),
            "female armor picker uses gfx014 only: {files:?}"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-picker-female-armor.png");
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // Switch gender to male: live label/thumbnail/preview update and undo restores.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec2"),
        value: 1,
    }));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &armor_doc);
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Armor"),
            "male armor thumbnail/tooltip: {}",
            h.ui()[spec1_button].hint_text()
        );
        let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview") else {
            panic!("item preview");
        };
        let scene = h.ui()[preview.character_viewport]
            .renderer()
            .scene()
            .clone();
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 13),
            "male armor preview draws the male armor library"
        );
    }
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: armor_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("male armor picker open");
        let files = picker.entry_files();
        assert!(
            !files.is_empty()
                && files
                    .iter()
                    .all(|(_, file, pair)| file == "gfx013" && pair.is_none()),
            "male armor picker uses gfx013 only: {files:?}"
        );
    }
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let _ = h.render();
    {
        let editor = w2_editor(&h, &armor_doc);
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Armor"),
            "redo keeps the male armor presentation"
        );
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();

    // 3. Weapon: male thumbnail, male+female side-by-side picker.
    let weapon_doc = open_general(&mut h, "items", &weapon_key);
    assert_editor_audits(&mut h, &weapon_doc, "Weapon 1600");
    {
        let editor = w2_editor(&h, &weapon_doc);
        let spec1_button = editor.gfx_picker_buttons[&FieldPath::new("spec1")];
        assert!(h.ui()[spec1_button].is_visible());
        assert!(
            h.ui()[spec1_button].hint_text().contains("Male Weapons"),
            "weapon thumbnail is the male library: {}",
            h.ui()[spec1_button].hint_text()
        );
    }
    save_app_screenshot(&mut h, "m48-b2-item-weapon.png");
    h.send(Msg::Gfx(GfxMsg::OpenPicker {
        doc: weapon_doc.clone(),
        path: FieldPath::new("spec1"),
    }));
    let _ = h.render();
    {
        let picker = h.app().gfx_picker.as_ref().expect("weapon picker open");
        let files = picker.entry_files();
        assert!(!files.is_empty(), "weapon picker has entries");
        assert!(
            files
                .iter()
                .any(|(_, file, pair)| file == "gfx017" && pair.as_deref() == Some("gfx018")),
            "weapon picker pairs male and female libraries: {files:?}"
        );
        assert!(
            !picker.image_indices().is_empty(),
            "weapon picker has side-by-side thumbnails"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-picker-weapon.png");
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();

    // 4. NPC Quest: Combat and Drops tabs disabled; General enabled.
    let quest_doc = open_general(&mut h, "npcs", &quest_npc);
    assert_editor_audits(&mut h, &quest_doc, "Quest NPC 1600");
    {
        let editor = w2_editor(&h, &quest_doc);
        for caption in ["Combat", "Drops"] {
            let tab = editor
                .tab_layouts
                .iter()
                .find(|tab| tab.caption == caption)
                .unwrap_or_else(|| panic!("{caption} tab"));
            assert!(!tab.enabled.get(), "{caption} tab disabled for Quest NPC");
            let sheet = tab.sheet.expect("tab sheet");
            assert!(!h.ui()[sheet].is_enabled());
            assert!(
                h.ui()[sheet].hint_text().contains("Not used by Quest NPCs"),
                "{caption} tooltip: {}",
                h.ui()[sheet].hint_text()
            );
            assert!(
                tab.sections.iter().all(|section| section.collapsed.get()),
                "{caption} sections collapse"
            );
        }
        assert!(
            editor
                .tab_layouts
                .iter()
                .find(|tab| tab.caption == "General")
                .is_some_and(|tab| tab.enabled.get()),
            "General tab stays enabled"
        );
        if let Some(talk) = editor.tab_layouts.iter().find(|tab| tab.caption == "Talk") {
            assert!(talk.enabled.get(), "Talk applies to every NPC type");
        }
        if let Some(behavior) = editor.fields.get(&FieldPath::new("behavior_id")) {
            assert!(matches!(behavior, FieldBinding::Ref { .. }));
            if let FieldBinding::Ref { field } = behavior {
                assert_eq!(field.current_table().as_deref(), Some("quests"));
            }
        }
        let captions: Vec<String> = editor
            .references
            .links
            .iter()
            .map(|link| h.ui()[*link].caption().to_owned())
            .collect();
        assert!(
            captions.iter().all(|caption| !caption.contains('#')),
            "reference captions have no raw # index: {captions:?}"
        );
        assert!(
            editor.range_label(&FieldPath::new("behavior_id")).is_none(),
            "behaviour id has no range label"
        );
    }
    save_app_screenshot(&mut h, "m48-b2-npc-quest-general.png");

    // 5. NPC Passive: kill-steal protection choice wins over the polymorphic ref.
    let passive_doc = open_general(&mut h, "npcs", &passive_npc);
    assert_editor_audits(&mut h, &passive_doc, "Passive NPC 1600");
    {
        let editor = w2_editor(&h, &passive_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("behavior_id"))
                .map(|meta| meta.label.as_str()),
            Some("Kill-steal protection")
        );
        let binding = editor
            .fields
            .get(&FieldPath::new("behavior_id"))
            .expect("behavior binding");
        let FieldBinding::Choice { labels, .. } = binding else {
            panic!("Passive behaviour id is a choice: {binding:?}");
        };
        assert_eq!(labels, &["Protected".to_owned(), "Unprotected".to_owned()]);
        assert!(editor.range_label(&FieldPath::new("boss")).is_none());
        assert!(editor.range_label(&FieldPath::new("child")).is_none());
    }
    save_app_screenshot(&mut h, "m48-b2-npc-passive-general.png");

    // 6. NPC Shop: behaviour id presents the shop picker.
    let shop_doc = open_general(&mut h, "npcs", &shop_npc);
    assert_editor_audits(&mut h, &shop_doc, "Shop NPC 1600");
    {
        let editor = w2_editor(&h, &shop_doc);
        assert_eq!(
            editor
                .field_meta
                .get(&FieldPath::new("behavior_id"))
                .map(|meta| meta.label.as_str()),
            Some("Shop")
        );
        let binding = editor
            .fields
            .get(&FieldPath::new("behavior_id"))
            .expect("behavior binding");
        let FieldBinding::Ref { field } = binding else {
            panic!("Shop behaviour id is a ref: {binding:?}");
        };
        assert_eq!(field.current_table().as_deref(), Some("shops"));
    }
    save_app_screenshot(&mut h, "m48-b2-npc-shop-general.png");

    // 7. Class: Stats group help inline.
    let class_doc = open_general(&mut h, "classes", &class_key);
    assert_editor_audits(&mut h, &class_doc, "Class 1600");
    {
        let editor = w2_editor(&h, &class_doc);
        let stats = editor.tab_layouts[0]
            .sections
            .iter()
            .find(|section| section.caption == "Stats")
            .expect("Stats section");
        let help = stats.group_help.expect("Stats group help label");
        assert!(h.ui()[help].is_visible());
        assert!(
            h.ui()[help]
                .caption()
                .contains("Bonus stat points every character of this class"),
            "Stats group help: {}",
            h.ui()[help].caption()
        );
    }
    save_app_screenshot(&mut h, "m48-b2-class.png");
}
