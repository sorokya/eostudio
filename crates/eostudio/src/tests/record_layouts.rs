use super::harness::*;

#[test]
fn m46_r1_record_editor_layout_fits_groups_across_sizes_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m46_r1_record_editor_layout: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m46_r1_record_editor_layout: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-r1-layout");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial_project);
    let npc_key = npc_with_drops(&initial_project)
        .or_else(|| {
            initial_project
                .tables
                .get("npcs")
                .and_then(|npcs| npcs.keys().next().cloned())
        })
        .expect("an NPC");
    let spell_key = initial_project
        .tables
        .get("spells")
        .and_then(|spells| spells.keys().next().cloned())
        .expect("a spell");
    let class_key = initial_project
        .tables
        .get("classes")
        .and_then(|classes| classes.keys().next().cloned())
        .expect("a class");
    let shop_key = initial_project
        .tables
        .get("shops")
        .and_then(|shops| {
            shops
                .iter()
                .find(|(_, record)| {
                    matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                })
                .map(|(key, _)| key)
                .or_else(|| shops.keys().next())
        })
        .cloned()
        .expect("a shop");
    let documents = [
        ("items", item_key),
        ("npcs", npc_key),
        ("spells", spell_key),
        ("classes", class_key),
        ("shops", shop_key),
    ];
    for (width, height) in [(1100, 720), (1280, 800), (900, 700)] {
        let _hooks = TestHooks::set(Some(config.clone()), Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
        }
        for (table, key) in &documents {
            let doc = DocKey::Record {
                table: (*table).to_owned(),
                key: key.clone(),
            };
            h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
            let _ = h.render();
            let _ = h.render();
            let captions = {
                let editor = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("record editor");
                editor.tab_captions()
            };
            for caption in &captions {
                select_doc_tab(&mut h, &doc, caption);
                let editor = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("record editor")
                    .clone();
                let scroll_height = h
                    .widget_rect(editor.scroll)
                    .map(|rect| rect.height)
                    .unwrap_or(0);
                assert!(
                    scroll_height > 40,
                    "{table} {key} at {width}x{height}, tab {caption:?} lost its visible page area: {scroll_height}"
                );
                let violations = editor.layout_violations(h.ui(), 4);
                assert!(
                    violations.is_empty(),
                    "{table} {key} at {width}x{height}, tab {caption:?} has layout violations: {violations:#?}"
                );
                let readability = editor.readability_violations(h.ui(), 120);
                assert!(
                    readability.is_empty(),
                    "{table} {key} at {width}x{height}, tab {caption:?} readability violations: {readability:#?}"
                );
                let record_rect = h
                    .widget_rect(editor.record_group())
                    .expect("Record group visible");
                assert!(
                    record_rect.width >= 280,
                    "{table} {key} at {width}x{height}: Record group {} px, minimum 280 px",
                    record_rect.width
                );
            }
            if *table == "items" {
                // The remaining item previews reflow with no gap between them,
                // and the Pillow preview controls are gone.
                let editor = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("item editor")
                    .clone();
                let RecordPreview::Item(preview) = editor.preview.as_ref().expect("item preview")
                else {
                    panic!("item preview");
                };
                let (inventory, ground, character, directions) = (
                    preview.icon_viewport,
                    preview.ground_viewport,
                    preview.character_viewport,
                    preview.direction_buttons,
                );
                let inventory_rect = h.widget_rect(inventory).expect("inventory preview");
                let ground_rect = h.widget_rect(ground).expect("ground preview");
                let character_rect = h.widget_rect(character).expect("equipment preview");
                let direction_rect = h.widget_rect(directions[0]).expect("direction button");
                assert!(
                    ground_rect.x >= inventory_rect.right()
                        && ground_rect.x - inventory_rect.right() <= 16,
                    "inventory -> ground gap: {inventory_rect:?} -> {ground_rect:?}"
                );
                assert!(
                    character_rect.x >= ground_rect.right()
                        && character_rect.x - ground_rect.right() <= 16,
                    "ground -> equipment gap: {ground_rect:?} -> {character_rect:?}"
                );
                assert!(
                    direction_rect.x >= character_rect.right()
                        && direction_rect.x - character_rect.right() <= 16,
                    "equipment -> direction gap: {character_rect:?} -> {direction_rect:?}"
                );
                let ground_scene = h.ui()[ground].renderer().scene().clone();
                assert!(
                    !ground_scene
                        .sprites
                        .iter()
                        .any(|sprite| sprite.src == BitmapRef::new(3, 100)),
                    "the item ground preview never uses the pillow resource 100"
                );
                let source = h.app().bitmaps.clone().expect("bitmap source");
                let ground = crate::iso_stage::ground_tile(&initial_project, &source)
                    .expect("real ground tile");
                let tile_sprite = ground_scene
                    .sprites
                    .iter()
                    .find(|sprite| sprite.src == ground)
                    .expect("item ground tile sprite");
                assert_eq!(
                    source.size(tile_sprite.src),
                    Some((64, 32)),
                    "the item preview uses a single-frame ground tile, not an animated sheet"
                );
                let ground_anchor = crate::iso_stage::stage_anchor(140, 96);
                assert!(
                    ground_scene
                        .sprites
                        .iter()
                        .any(|sprite| sprite.src == ground && sprite.dst == ground_anchor),
                    "the ground tile is drawn on the center tile"
                );
                assert!(
                    !ground_scene.lines.is_empty(),
                    "the item ground preview has iso grid lines"
                );
                assert!(
                    source.pixels(ground).is_some_and(|image| {
                        image
                            .pixels
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .any(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
                    }),
                    "the ground tile is a real non-black tile"
                );
                assert_iso_fills_view(&ground_scene, &source, 140, 96, "Item Ground");
                assert_character_on_centre_tile(
                    &ground_scene,
                    &source,
                    Some(ground),
                    140,
                    96,
                    CentreTileAnchor::Centred,
                    "Item Ground",
                );
                let character_scene = h.ui()[character].renderer().scene().clone();
                assert_iso_fills_view(&character_scene, &source, 150, 140, "Item Equipment");
                assert_character_on_centre_tile(
                    &character_scene,
                    &source,
                    Some(ground),
                    150,
                    140,
                    CentreTileAnchor::Feet,
                    "Item Equipment",
                );
                let record_rect = h
                    .widget_rect(editor.record_group())
                    .expect("Record group visible");
                if width == 900 {
                    let preview_rect = h
                        .widget_rect(editor.preview.as_ref().expect("item preview").group())
                        .expect("preview group visible");
                    assert!(
                        record_rect.y >= preview_rect.bottom(),
                        "at 900 px the Record group stacks under the preview: {record_rect:?} vs {preview_rect:?}"
                    );
                    assert!(
                        record_rect.width >= 600,
                        "stacked Record group uses the full width: {record_rect:?}"
                    );
                } else {
                    let preview_rect = h
                        .widget_rect(editor.preview.as_ref().expect("item preview").group())
                        .expect("preview group visible");
                    assert!(
                        record_rect.x >= preview_rect.right(),
                        "at {width} px the Record group sits beside the preview: {record_rect:?} vs {preview_rect:?}"
                    );
                }
                select_doc_tab(&mut h, &doc, "General");
                let (name_widget, scroll) = {
                    let editor = h
                        .app()
                        .documents
                        .iter()
                        .find(|document| document.key == doc)
                        .and_then(|document| document.editor.as_ref())
                        .expect("item editor");
                    let name = match editor.fields.get(&FieldPath::new("name")) {
                        Some(FieldBinding::Str { widget }) => *widget,
                        other => panic!("item name binding: {other:?}"),
                    };
                    (name, editor.scroll)
                };
                focus_with_tab(&mut h, name_widget);
                h.ui()[scroll].scroll_to(Point::new(0, 0));
                let _ = h.render();
                if width == 1100 {
                    save_app_screenshot(&mut h, "m46-r1-item-1100.png");
                } else if width == 900 {
                    save_app_screenshot(&mut h, "m46-r1-item-900.png");
                }
            }
            if *table == "npcs" && width == 900 {
                select_doc_tab(&mut h, &doc, "General");
                let scroll = h
                    .app()
                    .documents
                    .iter()
                    .find(|document| document.key == doc)
                    .and_then(|document| document.editor.as_ref())
                    .expect("NPC editor")
                    .scroll;
                h.ui()[scroll].scroll_to(Point::new(0, 0));
                let _ = h.render();
                save_app_screenshot(&mut h, "m46-r1-npc-900.png");
            }
        }
    }
}

#[test]
fn m47_u1_record_editor_layouts_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_u1_record_editor_layouts: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_u1_record_editor_layouts: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-u1");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial_project);
    let npc_key = u1_find_npc_with_drops_and_talk(&initial_project)
        .or_else(|| npc_with_drops(&initial_project))
        .or_else(|| {
            initial_project
                .tables
                .get("npcs")
                .and_then(|t| t.keys().next().cloned())
        })
        .expect("an NPC");
    if let Some(mut record) = initial_project
        .tables
        .get("npcs")
        .and_then(|records| records.get(&npc_key))
        .cloned()
    {
        record.insert("boss".to_owned(), Value::Int(3));
        initial_project.insert_record("npcs", npc_key.clone(), record);
    }
    let root = project_dir.to_string_lossy().into_owned();
    initial_project
        .save(&NativeFs, &root)
        .expect("resave project with boss 3");
    let spell_key = initial_project
        .tables
        .get("spells")
        .and_then(|spells| spells.keys().next().cloned())
        .expect("a spell");
    let class_key = initial_project
        .tables
        .get("classes")
        .and_then(|classes| classes.keys().next().cloned())
        .expect("a class");
    let (shop_key, craft_index) = u1_find_shop_with_trades_and_crafts(&initial_project)
        .or_else(|| {
            initial_project.tables.get("shops").and_then(|shops| {
                shops
                    .iter()
                    .find(|(_, record)| {
                        matches!(record.get("crafts"), Some(Value::List(rows)) if !rows.is_empty())
                    })
                    .map(|(key, _)| (key.clone(), 0))
            })
        })
        .expect("a shop with trades and crafts");
    let inn_key = u1_find_inn_with_map(&initial_project).expect("an inn");
    let (master_key, master_row) = u1_find_skill_master(&initial_project).expect("a skill master");

    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    assert!(
        h.wait_for_message(Duration::from_secs(30)),
        "project load did not deliver a message"
    );
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");
    // The skill requirement element carries a spell ref in the preset schema.
    let requirement_ref = project
        .schema("skill_masters")
        .and_then(|schema| schema.field("skills"))
        .and_then(|field| match &field.ty {
            eostudio_core::schema::FieldType::List { item, .. } => match item.as_ref() {
                eostudio_core::schema::FieldType::Struct(fields) => fields
                    .iter()
                    .find(|field| field.name == "skill_requirements"),
                _ => None,
            },
            _ => None,
        })
        .and_then(|field| field.element_reference.clone());
    assert_eq!(
        requirement_ref,
        Some(eostudio_core::schema::FieldRef::Table("spells".to_owned())),
        "skill_requirements elements carry a spell ref"
    );

    // 1. Tab sets per table (no Used by tab: references live in the Record panel).
    let checks = [
        ("items", item_key.clone(), vec!["General", "Stats"]),
        (
            "npcs",
            npc_key.clone(),
            vec!["General", "Combat", "Drops", "Talk"],
        ),
        ("spells", spell_key.clone(), vec!["General", "Combat"]),
        ("shops", shop_key.clone(), vec![]),
        ("classes", class_key.clone(), vec!["General", "Stat Curve"]),
        ("inns", inn_key.clone(), vec![]),
        ("skill_masters", master_key.clone(), vec![]),
    ];
    for (table, key, expected) in &checks {
        let doc = DocKey::Record {
            table: (*table).to_owned(),
            key: key.clone(),
        };
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        let _ = h.render();
        let _ = h.render();
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .expect("record editor")
            .clone();
        let expected: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        if *table == "npcs" {
            let captions = editor.tab_captions();
            assert_eq!(captions.len(), 4, "npc tab set: {captions:?}");
            assert_eq!(captions[0], "General");
            assert_eq!(captions[1], "Combat");
            assert!(
                captions[2].starts_with("Drops ("),
                "the Drops tab carries its row count: {captions:?}"
            );
            assert_eq!(captions[3], "Talk");
        } else {
            assert_eq!(editor.tab_captions(), expected, "{table} tab set");
        }
        assert!(
            !editor
                .tab_captions()
                .iter()
                .any(|caption| caption.starts_with("Used by")),
            "{table} has no Used by tab"
        );
        if *table == "items" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(sections, vec!["General", "Requirements", "Equipment"]);
        }
        if *table == "npcs" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(sections, vec!["General"]);
        }
        if *table == "spells" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert!(
                sections.contains(&"Graphics".to_owned()) && sections.contains(&"Cost".to_owned()),
                "spell General page sections: {sections:?}"
            );
        }
        if *table == "inns" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(
                sections,
                vec!["Spawn", "Sleep", "Alternate Spawn", "Questions (3)"]
            );
        }
        if *table == "classes" {
            let sections: Vec<String> = editor.tab_layouts[0]
                .sections
                .iter()
                .map(|section| section.caption.clone())
                .collect();
            assert_eq!(sections, vec!["General", "Stats"]);
        }
    }

    // 2. Boss dropdown: 0 None, 1 Boss, 2 Boss (second rank icon); >2 preserved.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let (boss_combo, boss_note) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        let combo = match editor.fields.get(&FieldPath::new("boss")) {
            Some(FieldBinding::Choice { widget, labels }) => {
                assert_eq!(
                    labels,
                    &[
                        "None".to_owned(),
                        "Boss".to_owned(),
                        "Boss (second rank icon)".to_owned()
                    ]
                );
                *widget
            }
            other => panic!("boss is a choice combo: {other:?}"),
        };
        let note = editor
            .hint_label(&FieldPath::new("boss"))
            .expect("boss note label");
        (combo, note)
    };
    assert_eq!(h.ui()[boss_combo].text(), "Boss (second rank icon)");
    assert!(h.ui()[boss_note].is_visible());
    assert!(
        h.ui()[boss_note].caption().contains('3'),
        "boss 3 note mentions stored value: {}",
        h.ui()[boss_note].caption()
    );
    let boss_before = h
        .app()
        .open
        .as_ref()
        .and_then(|open| open.project.tables.get("npcs"))
        .and_then(|npcs| npcs.get(&npc_key))
        .and_then(|record| record.get("boss"))
        .cloned();
    assert_eq!(boss_before, Some(Value::Int(3)));
    // An unrelated repaint/refresh keeps value 3 byte-identically.
    for _ in 0..3 {
        h.render();
    }
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("npcs"))
            .and_then(|npcs| npcs.get(&npc_key))
            .and_then(|record| record.get("boss")),
        Some(&Value::Int(3))
    );
    // Pick "Boss" -> value becomes 1 and the note disappears.
    h.send(Msg::Editor(EditorMsg::Int {
        doc: npc_doc.clone(),
        path: FieldPath::new("boss"),
        value: 1,
    }));
    let _ = h.render();
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("npcs"))
            .and_then(|npcs| npcs.get(&npc_key))
            .and_then(|record| record.get("boss")),
        Some(&Value::Int(1))
    );
    assert_eq!(h.ui()[boss_combo].text(), "Boss");
    assert!(!h.ui()[boss_note].is_visible());
    // Child stays a checkbox.
    let child_is_checkbox = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == npc_doc)
        .and_then(|document| document.editor.as_ref())
        .is_some_and(|editor| {
            matches!(
                editor.fields.get(&FieldPath::new("child")),
                Some(FieldBinding::Checkbox { .. })
            )
        });
    assert!(child_is_checkbox, "child stays a checkbox");

    // 3. References live in the Record panel as a scrollable link list, not
    // as a bottom toggle or a tab.
    let (references_panel, references_heading, reference_count, record_group) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor");
        (
            editor.references.panel,
            editor.references.heading,
            editor.references.links.len(),
            editor.record_group(),
        )
    };
    assert!(reference_count > 0, "the NPC has references");
    assert!(
        h.ui()[references_heading]
            .caption()
            .starts_with(&format!("Referenced by ({reference_count})")),
        "references heading counts the sites: {}",
        h.ui()[references_heading].caption()
    );
    let references_rect = h
        .widget_rect(references_panel)
        .expect("references panel visible");
    let record_group_rect = h.widget_rect(record_group).expect("Record group visible");
    assert!(
        references_rect.x >= record_group_rect.x
            && references_rect.right() <= record_group_rect.right()
            && references_rect.y >= record_group_rect.y
            && references_rect.bottom() <= record_group_rect.bottom(),
        "references list sits inside the Record panel: {references_rect:?} in {record_group_rect:?}"
    );

    // 4. Item / NPC / spell / class screenshots and section layout.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-item-general.png");
    h.send(Msg::Document(DocumentMsg::Activate(npc_doc.clone())));
    let _ = h.render();
    {
        let scroll = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == npc_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("NPC editor")
            .scroll;
        h.ui()[scroll].scroll_to(Point::new(0, 0));
    }
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-npc-general.png");
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let spell_effect_key = scan_spell_with_effect(&project, &source);
    if let Some(effect_key) = spell_effect_key {
        let doc = DocKey::Record {
            table: "spells".to_owned(),
            key: effect_key,
        };
        h.send(Msg::Document(DocumentMsg::Open(doc)));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, "m47-u1-spell-general.png");
    } else {
        save_app_screenshot(&mut h, "m47-u1-spell-general.png");
    }
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(class_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-class.png");

    // 5. Shops: one untabbed page with Trades and Crafts lists; the craft
    // ingredients are slot columns in the crafts grid, not a nested grid.
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    h.send(Msg::Editor(EditorMsg::SectionTab {
        doc: shop_doc.clone(),
        tab: 0,
        section: 1,
    }));
    let _ = h.render();
    let _ = h.render();
    let (shop_scroll, trades_grid, crafts_grid, crafts_columns) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == shop_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("shop editor");
        assert!(
            editor.tab_captions().is_empty(),
            "shop editor has one untabbed page with its own list tabs"
        );
        let nested_path = format!("crafts[{craft_index}].ingredients");
        assert!(
            !editor.grids.contains_key(&FieldPath::new(nested_path)),
            "ingredients are slot columns, not a nested grid"
        );
        let crafts = editor
            .grids
            .get(&FieldPath::new("crafts"))
            .expect("crafts grid");
        assert_eq!(
            crafts.columns.len(),
            9,
            "crafted item plus four ingredient item/amount pairs"
        );
        (
            editor.scroll,
            editor
                .grids
                .get(&FieldPath::new("trades"))
                .expect("trades grid")
                .grid,
            crafts.grid,
            crafts.columns.len(),
        )
    };
    let _ = crafts_columns;
    let shop_scroll_rect = h.widget_rect(shop_scroll).expect("shop scroll visible");
    let crafts_grid_rect = h.widget_rect(crafts_grid).expect("crafts grid visible");
    assert!(
        crafts_grid_rect.height >= 80,
        "crafts grid is usable: {crafts_grid_rect:?} in {shop_scroll_rect:?}"
    );
    assert!(
        crafts_grid_rect.x >= shop_scroll_rect.x
            && crafts_grid_rect.right() <= shop_scroll_rect.right(),
        "crafts grid stays inside the panel width: {crafts_grid_rect:?} in {shop_scroll_rect:?}"
    );
    assert_eq!(
        h.ui()[crafts_grid].cols(),
        9,
        "crafts grid shows the crafted item and four ingredient slots"
    );
    if let Some(trades_rect) = h.widget_rect(trades_grid) {
        assert!(
            trades_rect.height >= 72,
            "trades grid is usable: {trades_rect:?} in {shop_scroll_rect:?}"
        );
        assert!(
            trades_rect.right() <= crafts_grid_rect.x
                || crafts_grid_rect.right() <= trades_rect.x
                || trades_rect.bottom() <= crafts_grid_rect.y
                || crafts_grid_rect.bottom() <= trades_rect.y,
            "trades and crafts grids do not overlap: {trades_rect:?} / {crafts_grid_rect:?}"
        );
    }
    h.ui()[shop_scroll].scroll_to(Point::new(0, 0));
    assert_eq!(h.ui()[shop_scroll].position().y, 0);
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-shop.png");

    // 6. Inn: one page with Spawn, Sleep, Alternate Spawn, Questions and a map link.
    let inn_doc = DocKey::Record {
        table: "inns".to_owned(),
        key: inn_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let (inn_scroll, map_link, map_key) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == inn_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("inn editor");
        let map_link = editor.tab_layouts[0]
            .sections
            .iter()
            .flat_map(|section| section.items.iter())
            .find_map(|item| match item {
                crate::editor::record::TabItem::Scalar(cell) if cell.field.name == "spawn_map" => {
                    cell.action_link
                }
                _ => None,
            })
            .expect("Show on map link on spawn_map");
        let map_key = h
            .app()
            .open
            .as_ref()
            .and_then(|open| open.project.tables.get("inns"))
            .and_then(|inns| inns.get(&inn_key))
            .and_then(|record| match record.get("spawn_map") {
                Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
                _ => None,
            });
        (editor.scroll, map_link, map_key)
    };
    let inn_editor = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == inn_doc)
        .and_then(|document| document.editor.as_ref())
        .expect("inn editor")
        .clone();
    let inn_violations = inn_editor.layout_violations(h.ui(), 4);
    assert!(
        inn_violations.is_empty(),
        "inn layout has no violations: {inn_violations:#?}"
    );
    let inn_readability = inn_editor.readability_violations(h.ui(), 120);
    assert!(
        inn_readability.is_empty(),
        "inn fields are readable: {inn_readability:#?}"
    );
    h.ui()[inn_scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-inn.png");
    if let Some(map_key) = map_key {
        h.click_widget(map_link);
        let _ = h.render();
        assert!(
            h.app()
                .documents
                .iter()
                .any(|document| document.key == DocKey::Map(map_key.clone())),
            "Show on map opens the inn spawn map"
        );
    }

    // 7. Skill master master-detail layout at 1100x720 and 900x700.
    let master_doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: master_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(master_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let _ = u1_assert_skill_master_layout(&mut h, &master_doc, "1100x720");
    let master_row = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        editor
            .master_details
            .get(&FieldPath::new("skills"))
            .map(|md| md.selected_row.get())
            .unwrap_or(master_row)
    };
    assert!(master_row != usize::MAX, "a skill row is selected");
    let grid_row = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        let grid = editor
            .grids
            .get(&FieldPath::new("skills"))
            .expect("skills grid")
            .grid;
        let cell_spell = h.ui()[grid].cell(master_row, 0).to_owned();
        let cell_requires = h.ui()[grid].cell(master_row, 4).to_owned();
        let cell_count = h.ui()[grid].cell(master_row, 5).to_owned();
        assert!(!cell_spell.is_empty(), "skills row has a spell cell");
        assert!(
            cell_requires == "\u{2014}" || cell_requires.contains(' '),
            "stat requirements summary is readable: {cell_requires:?}"
        );
        assert!(
            cell_count == "\u{2014}" || cell_count.chars().all(|c| c.is_ascii_digit()),
            "required-spell count column uses a dash for none: {cell_count:?}"
        );
        grid
    };
    let _ = grid_row;
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-skill-master.png");
    // Selecting another skill row updates the detail pane to that row.
    let skill_rows = project
        .tables
        .get("skill_masters")
        .and_then(|masters| masters.get(&master_key))
        .and_then(|record| record.get("skills"))
        .and_then(|value| match value {
            Value::List(rows) => Some(rows.len()),
            _ => None,
        })
        .unwrap_or(0);
    if skill_rows >= 2 {
        let skills_grid = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == master_doc)
                .and_then(|document| document.editor.as_ref())
                .expect("skill master editor");
            editor
                .grids
                .get(&FieldPath::new("skills"))
                .expect("skills grid")
                .grid
        };
        h.ui()[skills_grid].select(Some((1, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: master_doc.clone(),
            path: FieldPath::new("skills"),
            row: 1,
        }));
        let _ = h.render();
        let (selected, price_value) = {
            let editor = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == master_doc)
                .and_then(|document| document.editor.as_ref())
                .expect("skill master editor");
            let selected = editor
                .master_details
                .get(&FieldPath::new("skills"))
                .map(|md| md.selected_row.get())
                .unwrap_or(usize::MAX);
            let price = match editor.fields.get(&FieldPath::new("skills[1].price")) {
                Some(FieldBinding::IntSpin { widget }) => *widget,
                other => panic!("row 1 price binding: {other:?}"),
            };
            (selected, h.ui()[price].get_value())
        };
        assert_eq!(selected, 1, "detail selection follows the skills list row");
        let expected_price = project
            .tables
            .get("skill_masters")
            .and_then(|masters| masters.get(&master_key))
            .and_then(|record| record.get("skills"))
            .and_then(|value| match value {
                Value::List(rows) => rows.get(1),
                _ => None,
            })
            .and_then(|row| match row {
                Value::Struct(skill) => match skill.get("price") {
                    Some(Value::Int(price)) => Some(*price as i32),
                    _ => None,
                },
                _ => None,
            });
        assert_eq!(Some(price_value), expected_price);
        h.ui()[skills_grid].select(Some((master_row, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: master_doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        let _ = h.render();
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 900, 700);
    let _ = h.render();
    let _ = h.render();
    let _ = u1_assert_skill_master_layout(&mut h, &master_doc, "900x700");
    h.ui().set_form_size(main_form, 1100, 720);
    let _ = h.render();
    let _ = h.render();

    // 8. Required-spells modal edits four slots with pickers and undoes in one step.
    let requires_before = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    let requires_button = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .master_details
                .get(&FieldPath::new("skills"))
                .and_then(|md| {
                    md.detail_lists
                        .iter()
                        .find(|list| list.field.name == "skill_requirements")
                        .map(|list| list.button)
                })
        })
        .expect("Required spells button");
    h.click_widget(requires_button);
    let _ = h.render();
    let _ = h.render();
    let modal = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        editor
            .ref_list_modal
            .clone()
            .expect("required-spells modal open")
    };
    assert_eq!(modal.slots, 4, "four spell slots");
    assert!(
        modal.entries.len() > 2,
        "modal list shows spells: {} entries",
        modal.entries.len()
    );
    assert!(
        modal
            .entries
            .iter()
            .skip(1)
            .all(|entry| !entry.name.is_empty()),
        "spell entries have names"
    );
    assert_eq!(
        h.ui()[modal.filter].placeholder_text(),
        "Filter spells\u{2026}",
        "the modal has a spell filter box"
    );
    assert!(h.ui()[modal.list].len() >= 2, "the spell list shows rows");
    // Check two different rows through the modal's own checklist.
    for (row, checked) in [(0usize, true), (1usize, true)] {
        h.send(Msg::Editor(EditorMsg::RefListToggle {
            doc: master_doc.clone(),
            row,
            checked,
        }));
        let _ = h.render();
        assert_eq!(
            h.ui()[modal.list].item(row).is_checked(),
            Some(true),
            "modal row {row} can be checked"
        );
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-u1-required-spells-modal.png");
    // The record is unchanged until OK.
    let during = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    assert_eq!(
        during, requires_before,
        "Cancel-before-OK leaves record unchanged"
    );
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: bevel::ModalResult::Ok,
    }));
    let _ = h.render();
    let after_ok = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    assert_ne!(after_ok, requires_before, "OK applies the picked spells");
    let expected_count = match &after_ok {
        Value::List(items) => items
            .iter()
            .filter(|item| match item {
                Value::Int(value) => *value != 0,
                Value::Ref(RefValue::None) => false,
                Value::Ref(_) => true,
                _ => false,
            })
            .count(),
        _ => 0,
    };
    let (modal_closed, requires_button_after) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| {
            editor
                .master_details
                .get(&FieldPath::new("skills"))
                .map(|md| {
                    let button = md
                        .detail_lists
                        .iter()
                        .find(|list| list.field.name == "skill_requirements")
                        .map(|list| list.button)
                        .unwrap_or(requires_button);
                    (editor.ref_list_modal.is_none(), button)
                })
        })
        .unwrap_or((false, requires_button));
    let button_caption = h.ui()[requires_button_after].caption().to_owned();
    assert!(modal_closed, "OK closes the modal");
    assert_eq!(
        button_caption,
        format!("Required spells ({expected_count})\u{2026}"),
        "Required spells button shows the updated count"
    );
    // One undo restores all slots.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let after_undo = {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        edit::value_at(
            &open.project,
            &target,
            &FieldPath::new(format!("skills[{master_row}].skill_requirements")),
        )
        .expect("skill_requirements value")
    };
    assert_eq!(
        after_undo, requires_before,
        "one undo restores all four required-spell slots"
    );
    drop(hooks);
}

#[test]
fn m47_w2_record_editors_compact_layout_thumbnails_drops_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w2_record_editors: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w2_record_editors: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w2");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let item_key = m46_item_for_screenshot(&initial);
    let npc_key = u1_find_npc_with_drops_and_talk(&initial)
        .or_else(|| npc_with_drops(&initial))
        .or_else(|| {
            initial
                .tables
                .get("npcs")
                .and_then(|t| t.keys().next().cloned())
        })
        .expect("an NPC");
    let class_key = m47_v1_sorted_keys(&initial, "classes")
        .into_iter()
        .next()
        .expect("a class");
    let (shop_key, craft_index) = u1_find_shop_with_trades_and_crafts(&initial)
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
    let (master_key, master_row) = u1_find_skill_master(&initial).expect("a skill master");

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
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let spell_key = scan_spell_with_effect(&project, &source)
        .or_else(|| m47_v1_sorted_keys(&project, "spells").into_iter().next())
        .expect("a spell");

    // 1. Item General/Stats: compact header preview beside the Record group,
    // fixed-width spin boxes, growing text, inline graphic thumbnail button.
    let item_doc = DocKey::Record {
        table: "items".to_owned(),
        key: item_key.clone(),
    };
    h.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &item_doc, "General");
    let _ = h.render();
    let item_editor = w2_editor(&h, &item_doc);
    let item_violations = item_editor.layout_violations(h.ui(), 4);
    assert!(
        item_violations.is_empty(),
        "item layout violations: {item_violations:#?}"
    );
    let item_readability = item_editor.readability_violations(h.ui(), 120);
    assert!(
        item_readability.is_empty(),
        "item readability violations: {item_readability:#?}"
    );
    let item_preview = item_editor.preview.as_ref().expect("item preview");
    let preview_rect = h
        .widget_rect(item_preview.group())
        .expect("item preview group");
    assert!(
        preview_rect.height <= 136,
        "item preview is compact: {preview_rect:?}"
    );
    let record_rect = h
        .widget_rect(item_editor.record_group())
        .expect("item Record group");
    assert!(
        record_rect.x >= preview_rect.right(),
        "item Record group sits beside the preview: {record_rect:?} vs {preview_rect:?}"
    );
    // Every numeric spin box in the editor is compact (80..=110 px) and the
    // text name box still grows wider.
    let mut saw_spin = false;
    for (path, binding) in &item_editor.fields {
        if let FieldBinding::IntSpin { widget } = binding
            && let Some(rect) = h.widget_rect(*widget)
        {
            saw_spin = true;
            assert!(
                (80..=110).contains(&rect.width),
                "item spin {} width {} is compact",
                path.as_str(),
                rect.width
            );
        }
    }
    assert!(saw_spin, "item editor has compact spin boxes");
    let name_width = match item_editor.fields.get(&FieldPath::new("name")) {
        Some(FieldBinding::Str { widget }) => h.widget_rect(*widget).expect("name edit").width,
        other => panic!("item name binding: {other:?}"),
    };
    assert!(name_width > 110, "text input still grows: {name_width}");
    // Inline graphic field: thumbnail + library/resource label, compact spin
    // beside it, clicking the label opens the existing graphic picker.
    let graphic_path = FieldPath::new("graphic_id");
    let graphic_editor = w2_editor(&h, &item_doc);
    let graphic_button = *graphic_editor
        .gfx_picker_buttons
        .get(&graphic_path)
        .expect("item graphic button");
    let graphic_caption = h.ui()[graphic_button].caption().to_owned();
    let graphic_hint = h.ui()[graphic_button].hint_text().to_owned();
    assert!(
        graphic_caption.is_empty() && !graphic_caption.contains('#'),
        "graphic button shows no raw id text: {graphic_caption:?}"
    );
    assert!(
        graphic_hint.contains("Map Items"),
        "graphic button tooltip carries the library name: {graphic_hint:?}"
    );
    assert!(
        graphic_editor
            .gfx_fields
            .get(&graphic_path)
            .is_some_and(|gfx| {
                let (width, height) = gfx.image_size.get();
                width > 0 && height > 0 && height <= 40
            }),
        "item graphic field shows a fitted thumbnail image"
    );
    let graphic_spin = match graphic_editor.fields.get(&graphic_path) {
        Some(FieldBinding::IntSpin { widget }) => *widget,
        other => panic!("item graphic spin: {other:?}"),
    };
    let graphic_spin_rect = h.widget_rect(graphic_spin).expect("graphic spin");
    let graphic_button_rect = h.widget_rect(graphic_button).expect("graphic button");
    assert!(graphic_spin_rect.width <= 110);
    assert!(
        graphic_button_rect.x >= graphic_spin_rect.right(),
        "graphic button sits beside the numeric box: {graphic_button_rect:?} vs {graphic_spin_rect:?}"
    );
    let _ = graphic_editor;
    h.click_widget(graphic_button);
    let _ = h.render();
    assert!(
        h.app().gfx_picker.is_some(),
        "graphic button opens the gfx picker"
    );
    h.send(Msg::Gfx(GfxMsg::PickerResult(bevel::ModalResult::Cancel)));
    let _ = h.render();
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &item_doc);
    save_app_screenshot(&mut h, "m47-w2-item-general.png");
    select_doc_tab(&mut h, &item_doc, "Stats");
    w2_scroll_top(&mut h, &item_doc);
    let _ = h.render();
    save_app_screenshot(&mut h, "m47-w2-item-stats.png");

    // 2. NPC General: compact header/preview, collapsible help strip,
    // references in the Record panel, and the Drops grid fills the tab with rows.
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: npc_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &npc_doc, "General");
    w2_scroll_top(&mut h, &npc_doc);
    let npc_editor = w2_editor(&h, &npc_doc);
    let npc_violations = npc_editor.layout_violations(h.ui(), 4);
    assert!(
        npc_violations.is_empty(),
        "NPC layout violations: {npc_violations:#?}"
    );
    let npc_readability = npc_editor.readability_violations(h.ui(), 120);
    assert!(
        npc_readability.is_empty(),
        "NPC readability violations: {npc_readability:#?}"
    );
    let npc_preview_rect = h
        .widget_rect(npc_editor.preview.as_ref().expect("NPC preview").group())
        .expect("NPC preview group");
    assert!(
        npc_preview_rect.height <= 136,
        "NPC preview is compact: {npc_preview_rect:?}"
    );
    let npc_record_rect = h
        .widget_rect(npc_editor.record_group())
        .expect("NPC Record group");
    assert!(npc_record_rect.x >= npc_preview_rect.right());
    let help_rect = h.widget_rect(npc_editor.help_pane).expect("help strip");
    assert!(
        help_rect.height <= 36,
        "help strip is compact: {help_rect:?}"
    );
    assert!(
        h.ui()[npc_editor.help_body_label].is_visible(),
        "expanded help shows body"
    );
    h.click_widget(npc_editor.help_toggle);
    let _ = h.render();
    let npc_collapsed = w2_editor(&h, &npc_doc);
    assert!(!npc_collapsed.help_expanded.get(), "help collapses");
    let collapsed_rect = h
        .widget_rect(npc_collapsed.help_pane)
        .expect("collapsed help strip");
    assert!(
        collapsed_rect.height < help_rect.height,
        "collapsed help strip shrinks"
    );
    assert!(
        !h.ui()[npc_collapsed.help_body_label].is_visible(),
        "collapsed help hides body"
    );
    h.click_widget(npc_collapsed.help_toggle);
    let _ = h.render();
    let npc_editor = w2_editor(&h, &npc_doc);
    assert!(npc_editor.help_expanded.get(), "help expands again");
    let references_panel = npc_editor.references.panel;
    let references_rect = h
        .widget_rect(references_panel)
        .expect("NPC references panel");
    let record_rect = h
        .widget_rect(npc_editor.record_group())
        .expect("NPC Record group");
    assert!(
        references_rect.x >= record_rect.x
            && references_rect.right() <= record_rect.right()
            && references_rect.bottom() <= record_rect.bottom(),
        "references list sits in the Record panel: {references_rect:?} in {record_rect:?}"
    );
    w2_scroll_top(&mut h, &npc_doc);
    save_app_screenshot(&mut h, "m47-w2-npc-general.png");

    select_doc_tab(&mut h, &npc_doc, "Drops");
    let _ = h.render();
    let _ = h.render();
    let npc_editor = w2_editor(&h, &npc_doc);
    let drops_grid = npc_editor
        .grids
        .get(&FieldPath::new("drops[0].drops"))
        .expect("drops grid")
        .grid;
    let drops_scroll = npc_editor.tab_scroll("Drops").expect("Drops scroll");
    let grid_rect = h.widget_rect(drops_grid).expect("drops grid visible");
    let scroll_rect = h.widget_rect(drops_scroll).expect("Drops scroll visible");
    assert!(h.ui()[drops_grid].rows() > 0, "drops grid has rows");
    assert!(
        grid_rect.height >= 72,
        "drops grid is tall enough to show rows: {grid_rect:?}"
    );
    assert!(
        grid_rect.bottom() <= scroll_rect.bottom(),
        "drops grid fits in the Drops tab: {grid_rect:?} in {scroll_rect:?}"
    );
    assert!(
        h.ui()[drops_grid].cell(0, 0) != "(empty slot)",
        "drops grid first row is visible and populated"
    );
    save_app_screenshot(&mut h, "m47-w2-npc-drops.png");

    // 3. Spell General: the effect preview uses the iso stage with a standing
    // target character (skin 0) and the effect layered over it; graphic fields
    // have inline thumbnails and labels.
    let spell_doc = DocKey::Record {
        table: "spells".to_owned(),
        key: spell_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(spell_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    select_doc_tab(&mut h, &spell_doc, "General");
    w2_scroll_top(&mut h, &spell_doc);
    let spell_editor = w2_editor(&h, &spell_doc);
    let spell_preview_rect = h
        .widget_rect(
            spell_editor
                .preview
                .as_ref()
                .expect("spell preview")
                .group(),
        )
        .expect("spell preview group");
    assert!(
        spell_preview_rect.height <= 136,
        "spell preview is compact: {spell_preview_rect:?}"
    );
    let spell_violations = spell_editor.layout_violations(h.ui(), 4);
    assert!(
        spell_violations.is_empty(),
        "spell layout violations: {spell_violations:#?}"
    );
    let spell_readability = spell_editor.readability_violations(h.ui(), 120);
    assert!(
        spell_readability.is_empty(),
        "spell readability violations: {spell_readability:#?}"
    );
    let RecordPreview::Spell(spell_preview) = spell_editor.preview.as_ref().expect("spell preview")
    else {
        panic!("spell preview");
    };
    let spell_scene = h.ui()[spell_preview.viewport].renderer().scene().clone();
    assert!(
        !spell_scene.lines.is_empty(),
        "spell preview has the iso stage grid"
    );
    assert!(
        spell_scene.sprites.iter().any(|sprite| sprite.src.gfx == 3),
        "spell preview has iso ground tiles"
    );
    assert!(
        spell_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX),
        "spell preview draws a target character body"
    );
    assert!(
        spell_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src.gfx == 24),
        "spell preview plays the effect sprites"
    );
    let character_index = spell_scene
        .sprites
        .iter()
        .position(|sprite| sprite.src.gfx == eostudio_render::CHARACTER_CELL_GFX)
        .expect("character sprite");
    let last_effect_index = spell_scene
        .sprites
        .iter()
        .rposition(|sprite| sprite.src.gfx == 24)
        .expect("effect sprite");
    assert!(
        last_effect_index > character_index,
        "effect layers draw over the target character"
    );
    let spell_icon_path = FieldPath::new("icon_id");
    let spell_icon_button = *spell_editor
        .gfx_picker_buttons
        .get(&spell_icon_path)
        .expect("spell icon button");
    assert!(
        h.ui()[spell_icon_button].caption().is_empty()
            && h.ui()[spell_icon_button]
                .hint_text()
                .contains("Spell Icons"),
        "spell icon thumbnail has no text and names the library in its tooltip"
    );
    let spell_effect_path = FieldPath::new("graphic_id");
    let spell_effect_button = *spell_editor
        .gfx_picker_buttons
        .get(&spell_effect_path)
        .expect("spell effect button");
    assert!(
        h.ui()[spell_effect_button].caption().is_empty()
            && h.ui()[spell_effect_button].hint_text().contains("Effects"),
        "spell effect thumbnail has no text and names the library in its tooltip"
    );
    w2_settle_thumbs(&mut h);
    save_app_screenshot(&mut h, "m47-w2-spell-general.png");

    // 4. Class: Stat group is a choice of formula stat groups by name.
    let class_doc = DocKey::Record {
        table: "classes".to_owned(),
        key: class_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(class_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let class_editor = w2_editor(&h, &class_doc);
    let (stat_combo, stat_labels) = match class_editor.fields.get(&FieldPath::new("stat_group")) {
        Some(FieldBinding::Choice { widget, labels }) => (*widget, labels.clone()),
        other => panic!("class stat_group is a choice: {other:?}"),
    };
    for expected in ["Melee", "Rogue", "Magic", "Archer", "Peasant"] {
        assert!(
            stat_labels.iter().any(|label| label == expected),
            "stat group {expected:?} in {stat_labels:?}"
        );
    }
    save_app_screenshot(&mut h, "m47-w2-class.png");
    h.send(Msg::Editor(EditorMsg::Int {
        doc: class_doc.clone(),
        path: FieldPath::new("stat_group"),
        value: 2,
    }));
    let _ = h.render();
    assert_eq!(h.ui()[stat_combo].text(), "Magic");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // 5. Inn: compact numeric boxes and ref link text no longer overlapping
    // its icon or the grey id.
    let inn_doc = DocKey::Record {
        table: "inns".to_owned(),
        key: inn_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    let inn_editor = w2_editor(&h, &inn_doc);
    let inn_violations = inn_editor.layout_violations(h.ui(), 4);
    assert!(
        inn_violations.is_empty(),
        "inn layout violations: {inn_violations:#?}"
    );
    let inn_readability = inn_editor.readability_violations(h.ui(), 120);
    assert!(
        inn_readability.is_empty(),
        "inn readability violations: {inn_readability:#?}"
    );
    for (path, binding) in &inn_editor.fields {
        if let FieldBinding::IntSpin { widget } = binding
            && let Some(rect) = h.widget_rect(*widget)
        {
            assert!(
                (80..=110).contains(&rect.width),
                "inn spin {} width {} is compact",
                path.as_str(),
                rect.width
            );
        }
    }
    let FieldBinding::Ref { field: spawn_ref } = inn_editor
        .fields
        .get(&FieldPath::new("spawn_map"))
        .expect("inn spawn map ref")
        .clone()
    else {
        panic!("spawn_map is a ref");
    };
    let link_rect = h.widget_rect(spawn_ref.link).expect("spawn map link");
    assert!(
        link_rect.width > 40,
        "ref link has room for icon + text: {link_rect:?}"
    );
    if h.ui()[spawn_ref.id].is_visible() {
        let id_rect = h.widget_rect(spawn_ref.id).expect("ref id visible");
        let caption = h.ui()[spawn_ref.link].caption().to_owned();
        let text_width = h.ui().text_size(&caption, false).width;
        assert!(
            id_rect.x >= link_rect.x + 21 + text_width,
            "ref id does not overlap link text: label {link_rect:?}, caption {caption:?} ({text_width}px), id {id_rect:?}"
        );
    }
    w2_scroll_top(&mut h, &inn_doc);
    save_app_screenshot(&mut h, "m47-w2-inn.png");

    // 6. Shop General after compact numbers and references in the Record panel.
    let shop_doc = DocKey::Record {
        table: "shops".to_owned(),
        key: shop_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(shop_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    w2_scroll_top(&mut h, &shop_doc);
    let shop_editor = w2_editor(&h, &shop_doc);
    let shop_violations = shop_editor.layout_violations(h.ui(), 4);
    assert!(
        shop_violations.is_empty(),
        "shop layout violations: {shop_violations:#?}"
    );
    let shop_readability = shop_editor.readability_violations(h.ui(), 120);
    assert!(
        shop_readability.is_empty(),
        "shop readability violations: {shop_readability:#?}"
    );
    save_app_screenshot(&mut h, "m47-w2-shop-general.png");
    let _ = craft_index;

    // 7. Skill master: ref link (Heal Self) has no icon/text overlap;
    // references live in the Record panel.
    let master_doc = DocKey::Record {
        table: "skill_masters".to_owned(),
        key: master_key.clone(),
    };
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(master_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    if let Some(skills_grid) = w2_editor(&h, &master_doc)
        .grids
        .get(&FieldPath::new("skills"))
        .map(|grid| grid.grid)
    {
        h.ui()[skills_grid].select(Some((master_row, 0)));
    }
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    let _ = h.render();
    let _ = h.render();
    let master_editor = w2_editor(&h, &master_doc);
    let skill_path = FieldPath::new(format!("skills[{master_row}].skill_id"));
    if let Some(FieldBinding::Ref { field: skill_ref }) = master_editor.fields.get(&skill_path) {
        let link_rect = h.widget_rect(skill_ref.link).expect("skill link");
        assert!(
            link_rect.width > 40,
            "skill ref link has room for icon + text: {link_rect:?}"
        );
        if h.ui()[skill_ref.id].is_visible() {
            let id_rect = h.widget_rect(skill_ref.id).expect("skill ref id");
            let caption = h.ui()[skill_ref.link].caption().to_owned();
            let text_width = h.ui().text_size(&caption, false).width;
            assert!(
                id_rect.x >= link_rect.x + 21 + text_width,
                "skill ref id does not overlap link text: {link_rect:?}, {caption:?}, {id_rect:?}"
            );
        }
    }
    let master_references = master_editor.references.panel;
    let master_references_rect = h
        .widget_rect(master_references)
        .expect("skill master references panel");
    let master_record_rect = h
        .widget_rect(master_editor.record_group())
        .expect("skill master Record group");
    assert!(
        master_references_rect.x >= master_record_rect.x
            && master_references_rect.right() <= master_record_rect.right()
            && master_references_rect.bottom() <= master_record_rect.bottom(),
        "skill master references list sits in the Record panel: {master_references_rect:?} in {master_record_rect:?}"
    );
    save_app_screenshot(&mut h, "m47-w2-skill-master.png");

    // 8. Ref picker drop-down: icon + name, dimmed key only (no #id), map
    // rows show the map name.
    w2_close_all(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(inn_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Ref(RefMsg::OpenPicker {
        doc: inn_doc.clone(),
        path: FieldPath::new("spawn_map"),
        filter: None,
    }));
    let _ = h.render();
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "map ref picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active ref picker")
        .to_vec();
    assert!(entries.len() > 1, "picker lists maps");
    let mut label_counts: std::collections::HashMap<String, usize> =
        std::collections::HashMap::new();
    for entry in entries.iter().skip(1) {
        *label_counts.entry(entry.label.to_lowercase()).or_default() += 1;
    }
    for entry in entries.iter().skip(1) {
        let key = entry.key.as_ref().expect("picker record key");
        assert!(
            !entry.label.starts_with('#')
                && entry
                    .detail
                    .as_deref()
                    .is_none_or(|detail| !detail.contains('#')),
            "picker row has no raw #id: {entry:?}"
        );
        if label_counts[&entry.label.to_lowercase()] == 1 {
            assert_eq!(
                entry.detail.as_deref(),
                None,
                "unique picker rows leave the right column empty, never a raw key: {entry:?}"
            );
        } else {
            assert!(
                entry
                    .detail
                    .as_deref()
                    .is_some_and(|detail| !detail.is_empty() && detail != key.as_str()),
                "equal-named picker rows say what differs, not the raw key: {entry:?}"
            );
        }
        let map_name = project
            .map_documents
            .get(key)
            .and_then(|map| {
                let schema = project.map_schema()?;
                Some(map_display_name(key, map, schema))
            })
            .unwrap_or_else(|| key.as_str().to_owned());
        assert!(
            entry.label == map_name || entry.label.starts_with(&format!("{map_name} (")),
            "map picker row shows the map name (with duplicate numbering when needed): {:?}",
            entry.label
        );
    }
    save_app_screenshot(&mut h, "m47-w2-ref-picker.png");
    h.send(Msg::Ref(RefMsg::Cancelled));
    let _ = h.render();

    // 9. 900x700: item and NPC previews stack under the Record group rule.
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
    small.send(Msg::Document(DocumentMsg::Open(item_doc.clone())));
    let _ = small.render();
    let _ = small.render();
    select_doc_tab(&mut small, &item_doc, "General");
    w2_settle_thumbs(&mut small);
    w2_scroll_top(&mut small, &item_doc);
    let item_small = w2_editor(&small, &item_doc);
    let small_preview = small
        .widget_rect(item_small.preview.as_ref().expect("item preview").group())
        .expect("item preview group visible");
    let small_record = small
        .widget_rect(item_small.record_group())
        .expect("item Record group");
    assert!(
        small_record.y >= small_preview.bottom(),
        "at 900 px the item Record group stacks under the preview: {small_record:?} vs {small_preview:?}"
    );
    let small_violations = item_small.layout_violations(small.ui(), 4);
    assert!(
        small_violations.is_empty(),
        "900 item layout violations: {small_violations:#?}"
    );
    let small_readability = item_small.readability_violations(small.ui(), 120);
    assert!(
        small_readability.is_empty(),
        "900 item readability violations: {small_readability:#?}"
    );
    let _ = small.render();
    save_app_screenshot(&mut small, "m47-w2-item-900.png");
    w2_close_all(&mut small);
    small.send(Msg::Document(DocumentMsg::Open(npc_doc.clone())));
    let _ = small.render();
    let _ = small.render();
    select_doc_tab(&mut small, &npc_doc, "General");
    w2_scroll_top(&mut small, &npc_doc);
    let npc_small = w2_editor(&small, &npc_doc);
    let small_npc_preview = small
        .widget_rect(npc_small.preview.as_ref().expect("NPC preview").group())
        .expect("NPC preview group visible");
    let small_npc_record = small
        .widget_rect(npc_small.record_group())
        .expect("NPC Record group");
    assert!(
        small_npc_record.y >= small_npc_preview.bottom(),
        "at 900 px the NPC Record group stacks under the preview: {small_npc_record:?} vs {small_npc_preview:?}"
    );
    let _ = small.render();
    save_app_screenshot(&mut small, "m47-w2-npc-900.png");
    drop(small);
}
