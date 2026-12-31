use super::harness::*;

#[test]
fn m47_w3_skill_master_modal_and_gfx_previews() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m47_w3 review fixes: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m47_w3 review fixes: client test data is missing");
        return;
    };
    let temp = TempDir::new("m47-w3");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    // 18. Skill master grid headers and column sizing at 900 and 1600 px.
    let (master_key, master_row) = u1_find_skill_master(&initial_project)
        .or_else(|| {
            m47_v1_sorted_keys(&initial_project, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("a skill master in the test data");
    for (width, height, shot) in [
        (900usize, 700usize, "m47-w3-skill-master-900.png"),
        (1600, 900, "m47-w3-skill-master-1600.png"),
    ] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut sh = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        while sh.app().open.is_none() {
            assert!(
                sh.wait_for_message(Duration::from_secs(30)),
                "project load did not deliver a message"
            );
        }
        let main_form = sh.app().form;
        {
            let __r = sh.ui().form_rect(main_form).unwrap_or_default();
            sh.ui()
                .set_form_bounds(main_form, __r.x, __r.y, width as i32, height as i32)
        };
        sh.paint();
        let master_doc = m47_v1_open_record(&mut sh, "skill_masters", &master_key);
        sh.paint();
        sh.paint();
        let grid = sh
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
            .expect("skills grid");
        let captions: Vec<String> = sh.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        assert_eq!(
            captions,
            vec![
                "Spell",
                "Level",
                "Class",
                "Price",
                "Stat requirements",
                "Required spells"
            ],
            "{width}px: shortened skill grid headers"
        );
        let widths: Vec<i32> = sh.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.width())
            .collect();
        for (index, caption) in captions.iter().enumerate() {
            let needed = sh.ui().text_size(caption, false).width + 13;
            assert!(
                widths[index] >= needed,
                "{width}px: header {caption:?} needs {needed}, has {}",
                widths[index]
            );
        }
        let rows = sh.ui()[grid].rows();
        let class_width = widths[2];
        for row in 0..rows {
            let text = sh.ui()[grid].cell(row, 2);
            if text.is_empty() {
                continue;
            }
            let needed = sh.ui().text_size(&text, false).width + 8 + 20 + 17;
            assert!(
                class_width >= needed,
                "{width}px: class cell {text:?} needs {needed}, has {class_width}"
            );
        }
        let grid_rect = sh.widget_rect(grid).expect("skills grid visible");
        let border = sh.ui().theme_metrics().field_border.max(0) * 2;
        let usable = (grid_rect.width - border).max(160);
        if width >= 1600 {
            assert_eq!(
                widths.iter().sum::<i32>(),
                usable,
                "1600px: all spare width is distributed across the columns"
            );
            assert!(
                widths[0] < widths[1..].iter().sum::<i32>(),
                "1600px: the Spell column does not take all spare width: {widths:?}"
            );
            assert!(
                widths[4] > sh.ui().text_size("Stat requirements", false).width + 14,
                "1600px: Stat requirements column is wider than its header: {widths:?}"
            );
            assert!(
                widths[5] > sh.ui().text_size("Required spells", false).width + 14,
                "1600px: Required spells column is wider than its header: {widths:?}"
            );
        } else {
            let spell_needed = sh.ui().text_size("Medium Heal", false).width + 8 + 20 + 17;
            assert!(
                widths[0] >= spell_needed,
                "900px: Spell column fits about twelve characters: {} < {spell_needed}",
                widths[0]
            );
            let requires_needed = sh.ui().text_size("INT 8, WIS 10", false).width + 8;
            assert!(
                widths[4] >= requires_needed,
                "900px: Stat requirements column shows its longest summary: {} < {requires_needed}",
                widths[4]
            );
            let required_spells_needed = sh.ui().text_size("Required spells", false).width + 14;
            assert!(
                widths[5] >= required_spells_needed,
                "900px: Required spells header fits: {} < {required_spells_needed}",
                widths[5]
            );
        }
        sh.paint();
        save_app_screenshot(&mut sh, shot);
    }

    set_startup_path_for_test(Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);

    // 19. Required-spells modal: its picker is anchored under the slot field.
    h.paint();
    if let Some(grid) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        h.ui()[grid].set_selected(Some((master_row, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: master_doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
    }
    h.paint();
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
    h.paint();
    h.paint();
    let modal = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.ref_list_modal.as_ref())
        .expect("required-spells modal open")
        .clone();
    assert!(
        h.ui()[modal.list].len() > 2,
        "the modal shows a searchable spell list"
    );
    assert_eq!(
        h.ui()[modal.filter].placeholder(),
        "Filter spells\u{2026}",
        "the spell list has a filter box"
    );
    let before_checked = h.ui()[modal.list].item(0).is_checked().unwrap_or(false);
    h.send(Msg::Editor(EditorMsg::RefListToggle {
        doc: master_doc.clone(),
        row: 0,
        checked: !before_checked,
    }));
    h.paint();
    save_app_screenshot(&mut h, "m47-w3-required-spells-list.png");
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: master_doc.clone(),
        result: bevel::ModalResult::Cancel,
    }));
    h.paint();
    assert!(
        h.app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .is_some_and(|editor| editor.ref_list_modal.is_none()),
        "modal closed after cancel"
    );

    // 22. Map Items (gfx023) preview drawn on the isometric stage.
    h.send(Msg::Document(DocumentMsg::CloseAll));
    h.paint();
    let items_doc = m47_v1_open_gfx(&mut h, "gfx023");
    h.paint();
    h.paint();
    {
        let (preview, has_ground) = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == items_doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("gfx023 document");
            (gfx.preview, gfx.iso_ground.is_some())
        };
        assert!(has_ground, "gfx023 preview gets an iso ground");
        let scene = h.ui()[preview].renderer().scene();
        assert!(
            !scene.lines.is_empty(),
            "gfx023 preview draws the iso stage grid"
        );
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src.gfx == 23),
            "gfx023 preview draws the ground item resource"
        );
    }
    save_app_screenshot(&mut h, "m47-w3-gfx023.png");

    // 23. Resource 1 (copyright bitmap) is a plain bitmap on black, not a stage sprite.
    for (file, shot) in [
        ("gfx003", "m47-w3-gfx003-resource1.png"),
        ("gfx022", "m47-w3-gfx022-resource1.png"),
    ] {
        h.send(Msg::Document(DocumentMsg::CloseAll));
        h.paint();
        let doc = m47_v1_open_gfx(&mut h, file);
        let row = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("graphics document");
            let row = gfx
                .visible
                .iter()
                .position(|entry| gfx.entries[*entry].id == 1)
                .expect("resource 1 row");
            let entry = &gfx.entries[gfx.visible[row]];
            assert!(
                crate::gfx_preview::entry_is_plain_bitmap(
                    h.app().bitmaps.as_ref().expect("bitmap source"),
                    file,
                    entry
                ),
                "{file} resource 1 is a plain bitmap"
            );
            row
        };
        h.send(Msg::Gfx(GfxMsg::DocSelect {
            doc: doc.clone(),
            row,
        }));
        w2_settle_thumbs(&mut h);
        h.paint();
        let (scene_preview, image_preview) = {
            let gfx = h
                .app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.gfx.as_ref())
                .expect("graphics document");
            (gfx.preview, gfx.image_preview.expect("image preview"))
        };
        assert!(
            !h.ui()[scene_preview].is_visible(),
            "{file} resource 1 hides the iso scene viewport"
        );
        assert!(
            h.ui()[image_preview].is_visible(),
            "{file} resource 1 shows the plain bitmap preview"
        );
        assert!(
            h.ui()[image_preview].image().is_some(),
            "{file} plain bitmap preview has an image"
        );
        save_app_screenshot(&mut h, shot);
    }
}

#[test]
fn m48_c_skill_master_and_map_spawn_stacks() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_c_skill_master_and_map_spawn_stacks: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_c_skill_master_and_map_spawn_stacks: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-c");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let mut initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let root = project_dir.to_string_lossy().into_owned();
    let (master_key, master_row) = u1_find_skill_master(&initial_project).expect("a skill master");
    let (stack_key, stack_tile, stack_count) =
        find_stacked_spawn_tile(&initial_project).expect("a stacked NPC spawn tile");
    let item_key_a = m46_item_for_screenshot(&initial_project);
    let item_key_b = initial_project
        .tables
        .get("items")
        .and_then(|items| {
            items.iter().find_map(|(key, record)| {
                (key != &item_key_a
                    && matches!(record.get("graphic_id"), Some(Value::Int(value)) if *value > 0))
                .then(|| key.clone())
            })
        })
        .unwrap_or_else(|| item_key_a.clone());
    // Put two ground chest items on a nearby tile of the same map so the
    // item-stack marker/leaf layout can be screenshotted.
    let item_tile = (stack_tile.0 + 8, stack_tile.1);
    let map_schema = initial_project.map_schema().expect("maps schema").clone();
    if let Some(map) = initial_project.map_document_mut(&stack_key) {
        for key in [&item_key_a, &item_key_b] {
            map.entity_layers.get_mut("chests").expect("chests").push(
                eostudio_core::map_model::entity_record(
                    &map_schema,
                    "chests",
                    &[
                        ("x", Value::Int(i64::from(item_tile.0))),
                        ("y", Value::Int(i64::from(item_tile.1))),
                        ("item", Value::Ref(RefValue::Key(key.clone()))),
                    ],
                ),
            );
        }
    }
    initial_project
        .save(&NativeFs, &root)
        .expect("resave project with item stack");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    {
        let __r = h.ui().form_rect(main_form).unwrap_or_default();
        h.ui().set_form_bounds(main_form, __r.x, __r.y, 1600, 900)
    };
    h.paint();

    // 1. Skill master: requirements panel title, no spell row, inline help,
    // and spell picking from the skills table.
    let master_doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    if let Some(grid) = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == master_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        h.ui()[grid].set_selected(Some((master_row, 0)));
    }
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: master_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    h.paint();
    h.paint();
    let (detail_group, detail_help, detail_has_spell, skills_grid) = {
        let editor = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == master_doc)
            .and_then(|document| document.editor.as_ref())
            .expect("skill master editor");
        let md = editor
            .master_details
            .get(&FieldPath::new("skills"))
            .expect("skills master-detail ui");
        let has_spell = md
            .detail_cells
            .iter()
            .any(|cell| cell.field.name == "skill_id")
            || editor
                .fields
                .keys()
                .any(|path| path.as_str().ends_with(".skill_id"));
        (
            md.detail_group,
            md.detail_help,
            has_spell,
            editor
                .grids
                .get(&FieldPath::new("skills"))
                .expect("skills grid")
                .grid,
        )
    };
    assert_eq!(
        h.ui()[detail_group].caption(),
        "Skill Requirements",
        "detail panel is renamed"
    );
    assert!(
        !detail_has_spell,
        "Skill Requirements panel has no Spell row"
    );
    assert!(h.ui()[detail_help].is_visible());
    assert_eq!(
        h.ui()[detail_help].caption(),
        "What a character needs before this master will teach the selected skill."
    );
    let help_rect = h.widget_rect(detail_help).expect("inline help visible");
    let detail_rect = h.widget_rect(detail_group).expect("detail group visible");
    assert!(help_rect.width > 60 && help_rect.height >= 13);
    assert!(help_rect.right() <= detail_rect.right());
    assert!(help_rect.bottom() <= detail_rect.bottom());
    save_app_screenshot(&mut h, "m48-c-skill-master-1600.png");

    // The Spell cell opens the shared spell picker with F2; picking changes the row.
    h.focus_widget(skills_grid);
    h.paint();
    h.press_key(InputKey::F(2), Modifiers::NONE);
    h.paint();
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "Spell cell opens the spell picker");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("active spell picker")
        .to_vec();
    let skill_path = FieldPath::new(format!("skills[{master_row}].skill_id"));
    let before = edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        &RecordRef::new("skill_masters", master_key.clone()),
        &skill_path,
    )
    .expect("skill id");
    let pick_index = entries
        .iter()
        .enumerate()
        .find_map(|(index, entry)| {
            entry
                .key
                .as_ref()
                .is_some_and(|key| Some(&Value::Ref(RefValue::Key(key.clone()))) != Some(&before))
                .then_some(index)
        })
        .expect("another spell in the picker");
    h.send(Msg::Ref(RefMsg::Picked(pick_index)));
    h.paint();
    let after = edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        &RecordRef::new("skill_masters", master_key.clone()),
        &skill_path,
    )
    .expect("skill id after pick");
    assert_ne!(
        after, before,
        "picking a spell updates the skills table row"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    let restored = edit::value_at(
        &h.app().open.as_ref().expect("open project").project,
        &RecordRef::new("skill_masters", master_key.clone()),
        &skill_path,
    )
    .expect("skill id after undo");
    assert_eq!(restored, before, "undo restores the row spell");

    // 2. Aeven stacked spawns at 100% and 200% with the tooltip.
    m47_v1_close_all_docs(&mut h);
    let map_doc = m47_v1_open_map(&mut h, &stack_key);
    for zoom in [100u16, 200] {
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: map_doc.clone(),
            zoom,
        }));
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: map_doc.clone(),
            tile: Some(stack_tile),
        }));
        h.paint();
        h.paint();
        // Let the destination-tile highlight expire before capturing the screenshot.
        h.run_timers_after(Duration::from_millis(1400));
        h.paint();
        // Hover a leaf first: it resolves to the shared tile.
        if let Some(leaf_point) = m48_c_leaf_screen_point(&h, &map_doc, stack_tile, 0, stack_count)
        {
            h.pointer_move(leaf_point);
            h.paint();
            let hovered = m47_v1_map_doc(&h, &map_doc).and_then(|map| map.hovered_tile());
            assert_eq!(
                hovered,
                Some(stack_tile),
                "leaf hit-testing targets the stacked tile at {zoom}%"
            );
        }
        let (point, _) =
            m47_v1_map_tile_point(&h, &map_doc, stack_tile).expect("stack tile screen point");
        h.pointer_move(point);
        h.paint();
        h.pointer_move(Point::new(point.x + 1, point.y));
        h.paint();
        h.run_timers_after(Duration::from_millis(800));
        h.paint();
        let status = m47_v1_map_doc(&h, &map_doc).map(|map| map.status);
        let hint = status
            .map(|status| {
                h.ui()[status]
                    .text(map_doc::PANEL_SPECIALS)
                    .unwrap_or("")
                    .to_owned()
            })
            .unwrap_or_default();
        assert!(
            !h.ui().has_tooltip(),
            "the map view shows no tooltip at {zoom}%"
        );
        assert!(
            !hint.is_empty() && hint != "—",
            "the status bar lists the stacked spawns at {zoom}%: {hint:?}"
        );
        save_app_screenshot(&mut h, &format!("m48-c-aeven-stack-{zoom}.png"));
        h.pointer_leave();
        h.paint();
    }
    // A single spawn keeps the same marker on its own tile with no leaf.
    let (viewport, scene) = {
        let viewport = m47_v1_map_doc(&h, &map_doc)
            .map(|map| map.viewport)
            .expect("map doc");
        (viewport, h.ui()[viewport].renderer().scene().clone())
    };
    let _ = viewport;
    let markers: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| eostudio_render::map::is_fitted_marker(sprite.src))
        .collect();
    assert!(
        !markers.is_empty(),
        "fitted spawn markers remain visible with the layer on"
    );
    h.send(Msg::Map(MapMsg::ToggleOverlays {
        doc: map_doc.clone(),
        visible: false,
    }));
    h.paint();
    let scene = {
        let viewport = m47_v1_map_doc(&h, &map_doc)
            .map(|map| map.viewport)
            .expect("map doc");
        h.ui()[viewport].renderer().scene().clone()
    };
    assert!(
        scene.sprites.iter().all(|sprite| {
            sprite.src.gfx != eostudio_render::map::EDITOR_MARKER_GFX
                || eostudio_render::map::is_fitted_marker(sprite.src)
                || sprite.src.id >= eostudio_render::map::STACK_BADGE_BASE
        }),
        "editor overlays toggle hides warp/sign markers"
    );
    assert!(
        scene.lines.is_empty(),
        "stack connector lines are never drawn"
    );
    h.send(Msg::Map(MapMsg::ToggleOverlays {
        doc: map_doc.clone(),
        visible: true,
    }));
    h.paint();

    // 3. Ground item stack: one marker, leafed items, tooltip, leaf hit-test.
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: map_doc.clone(),
        zoom: 100,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: map_doc.clone(),
        tile: Some(item_tile),
    }));
    h.paint();
    h.paint();
    h.run_timers_after(Duration::from_millis(1400));
    h.paint();
    if let Some(leaf_point) = m48_c_leaf_screen_point(&h, &map_doc, item_tile, 0, 2) {
        h.pointer_move(leaf_point);
        h.paint();
        assert_eq!(
            m47_v1_map_doc(&h, &map_doc).and_then(|map| map.hovered_tile()),
            Some(item_tile),
            "item leaf hit-testing targets the stack tile"
        );
    }
    let (point, _) =
        m47_v1_map_tile_point(&h, &map_doc, item_tile).expect("item tile screen point");
    h.pointer_move(point);
    h.paint();
    h.pointer_move(Point::new(point.x + 1, point.y));
    h.paint();
    h.run_timers_after(Duration::from_millis(800));
    h.paint();
    assert!(
        !h.ui().has_tooltip(),
        "the map view shows no tooltip for an item stack"
    );
    let status = m47_v1_map_doc(&h, &map_doc).map(|map| map.status);
    let hint = status
        .map(|status| {
            h.ui()[status]
                .text(map_doc::PANEL_SPECIALS)
                .unwrap_or("")
                .to_owned()
        })
        .unwrap_or_default();
    assert!(
        hint.contains('\u{00d7}') && hint != "\u{2014}",
        "the status bar lists the items on the tile: {hint:?}"
    );
    let scene = {
        let viewport = m47_v1_map_doc(&h, &map_doc)
            .map(|map| map.viewport)
            .expect("map doc");
        h.ui()[viewport].renderer().scene().clone()
    };
    let item_origin = eostudio_render::map::tile_to_view((0, 0), item_tile);
    let item_center = (item_origin.0 + 32, item_origin.1 + 16);
    let item_markers: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| {
            eostudio_render::map::is_fitted_marker(sprite.src)
                && (sprite.dst.0 - item_center.0).abs() <= 100
                && (sprite.dst.1 - item_center.1).abs() <= 100
        })
        .collect();
    assert!(
        !item_markers.is_empty(),
        "item stack draws fitted item markers fanned around the tile"
    );
    assert!(scene.lines.is_empty(), "item stack has no connector lines");
    save_app_screenshot(&mut h, "m48-c-item-stack.png");
    h.pointer_leave();
    h.paint();
    drop(h);

    // 4. Skill master at 900x700 in a matching window.
    set_startup_path_for_test(Some(project_dir.clone()));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    {
        let __r = small.ui().form_rect(small_form).unwrap_or_default();
        small
            .ui()
            .set_form_bounds(small_form, __r.x, __r.y, 900, 700)
    };
    small.paint();
    let small_doc = m47_v1_open_record(&mut small, "skill_masters", &master_key);
    if let Some(grid) = small
        .app()
        .documents
        .iter()
        .find(|document| document.key == small_doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
    {
        small.ui()[grid].set_selected(Some((master_row, 0)));
    }
    small.send(Msg::Editor(EditorMsg::GridSelected {
        doc: small_doc.clone(),
        path: FieldPath::new("skills"),
        row: master_row,
    }));
    small.paint();
    small.paint();
    let _ = u1_assert_skill_master_layout(&mut small, &small_doc, "900x700");
    {
        let grid = small
            .app()
            .documents
            .iter()
            .find(|document| document.key == small_doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
            .expect("skills grid");
        let widths: Vec<i32> = small.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.width())
            .collect();
        let spell_needed = small.ui().text_size("Medium Heal", false).width + 8 + 20 + 17;
        assert!(
            widths[0] >= spell_needed,
            "900px Spell column fits 12 chars: {widths:?}"
        );
        let requires_needed = small.ui().text_size("INT 8, WIS 10", false).width + 8;
        assert!(
            widths[4] >= requires_needed,
            "900px Stat requirements column shows INT 8, WIS 10: {widths:?}"
        );
        assert!(
            widths[5] >= small.ui().text_size("Required spells", false).width + 14,
            "900px Required spells header fits: {widths:?}"
        );
    }
    save_app_screenshot(&mut small, "m48-c-skill-master-900.png");
}

// ---------------------------------------------------------------------------
// M4.8 D: skill master references panel in the Record group and legacy cleanup
// ---------------------------------------------------------------------------

#[test]
fn m48_d_skill_master_references_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m48_d_skill_master_references: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m48_d_skill_master_references: client test data is missing");
        return;
    };
    let temp = TempDir::new("m48-d");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial_project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let initial_refs = RefIndex::build(&initial_project);

    // Prefer a skill master that is actually referenced by an NPC and has a
    // spell row selected, so the Record panel list has rows to inspect.
    let mut master_choice = None;
    if let Some(masters) = initial_project.tables.get("skill_masters") {
        for (key, record) in masters {
            if initial_refs.count_refs_to("skill_masters", key) == 0 {
                continue;
            }
            let Some(Value::List(rows)) = record.get("skills") else {
                continue;
            };
            if let Some(row) = rows.iter().position(|row| match row {
                Value::Struct(skill) => {
                    matches!(skill.get("skill_id"), Some(Value::Ref(RefValue::Key(_))))
                }
                _ => false,
            }) {
                master_choice = Some((key.clone(), row));
                break;
            }
        }
    }
    let (master_key, master_row) = master_choice
        .or_else(|| u1_find_skill_master(&initial_project))
        .expect("a skill master");
    assert!(
        initial_refs.count_refs_to("skill_masters", &master_key) > 0,
        "chosen skill master has references in the test data"
    );

    let open_master = |h: &mut Harness<App>| -> DocKey {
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
            h.ui()[grid].set_selected(Some((master_row, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        h.paint();
        h.paint();
        doc
    };

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1600, 900).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let main_form = h.app().form;
    {
        let __r = h.ui().form_rect(main_form).unwrap_or_default();
        h.ui().set_form_bounds(main_form, __r.x, __r.y, 1600, 900)
    };
    h.paint();
    h.paint();

    let master_doc = open_master(&mut h);
    w2_settle_thumbs(&mut h);
    w2_scroll_top(&mut h, &master_doc);
    h.paint();
    h.paint();

    let editor = w2_editor(&h, &master_doc);
    let violations = editor.layout_violations(h.ui(), 4);
    assert!(
        violations.is_empty(),
        "skill master 1600 layout violations: {violations:#?}"
    );
    let readability = editor.readability_violations(h.ui(), 120);
    assert!(
        readability.is_empty(),
        "skill master 1600 readability violations: {readability:#?}"
    );
    assert!(
        !editor.references.links.is_empty(),
        "skill master has references listed in the Record panel"
    );
    assert!(!editor.references.links.is_empty());
    assert!(h.ui()[editor.references.scroll].is_visible());
    assert!(!h.ui()[editor.references.empty].is_visible());
    assert!(
        h.ui()[editor.references.heading]
            .caption()
            .starts_with(&format!(
                "Referenced by ({})",
                editor.references.links.len()
            )),
        "references heading: {}",
        h.ui()[editor.references.heading].caption()
    );
    let references_rect = h
        .widget_rect(editor.references.panel)
        .expect("skill master references panel");
    let record_rect = h
        .widget_rect(editor.record_group())
        .expect("skill master Record group");
    assert!(
        references_rect.x >= record_rect.x
            && references_rect.right() <= record_rect.right()
            && references_rect.y >= record_rect.y
            && references_rect.bottom() <= record_rect.bottom(),
        "skill master references sit in the Record panel: {references_rect:?} in {record_rect:?}"
    );
    assert!(
        references_rect.x > record_rect.x + record_rect.width / 3,
        "skill master references sit on the right side of the Record panel: {references_rect:?} in {record_rect:?}"
    );
    let first_link = *editor.references.links.first().expect("a reference link");
    for link in &editor.references.links {
        let caption = h.ui()[*link].caption().to_owned();
        assert!(!caption.is_empty(), "reference row has a readable name");
        assert!(
            !caption.contains('#'),
            "reference row shows a name without a raw id: {caption:?}"
        );
    }
    save_app_screenshot(&mut h, "m48-d-skill-master-1600.png");

    let before_docs = h.app().documents.len();
    h.click_widget(first_link);
    h.paint();
    h.paint();
    assert!(
        h.app().documents.len() > before_docs,
        "clicking a reference row opens the referencing record"
    );

    // 900x700 window: the same editor shrinks without clipping.
    drop(h);
    set_startup_path_for_test(Some(project_dir));
    let mut small = Harness::<App>::new(900, 700).expect("a GPU adapter");
    while small.app().open.is_none() {
        assert!(
            small.wait_for_message(Duration::from_secs(30)),
            "project load did not deliver a message"
        );
    }
    let small_form = small.app().form;
    {
        let __r = small.ui().form_rect(small_form).unwrap_or_default();
        small
            .ui()
            .set_form_bounds(small_form, __r.x, __r.y, 900, 700)
    };
    small.paint();
    small.paint();
    let small_doc = open_master(&mut small);
    w2_settle_thumbs(&mut small);
    w2_scroll_top(&mut small, &small_doc);
    small.paint();
    small.paint();
    let small_editor = w2_editor(&small, &small_doc);
    let small_violations = small_editor.layout_violations(small.ui(), 4);
    assert!(
        small_violations.is_empty(),
        "skill master 900 layout violations: {small_violations:#?}"
    );
    let small_readability = small_editor.readability_violations(small.ui(), 120);
    assert!(
        small_readability.is_empty(),
        "skill master 900 readability violations: {small_readability:#?}"
    );
    let small_references_rect = small
        .widget_rect(small_editor.references.panel)
        .expect("skill master references panel at 900");
    let small_record_rect = small
        .widget_rect(small_editor.record_group())
        .expect("skill master Record group at 900");
    assert!(
        small_references_rect.x >= small_record_rect.x
            && small_references_rect.right() <= small_record_rect.right()
            && small_references_rect.y >= small_record_rect.y
            && small_references_rect.bottom() <= small_record_rect.bottom(),
        "skill master references sit in the Record panel at 900: {small_references_rect:?} in {small_record_rect:?}"
    );
    let _ = u1_assert_skill_master_layout(&mut small, &small_doc, "900x700 m48-d");
    save_app_screenshot(&mut small, "m48-d-skill-master-900.png");
    drop(small);
}

#[test]
fn m11_final_skill_grid_paints_inactive_and_active_selection() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping m11_final_skill_grid_paints_selection: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping m11_final_skill_grid_paints_selection: client data missing");
        return;
    };
    let temp = TempDir::new("m11-final-skill-selection");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let initial = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (key, row) = u1_find_skill_master(&initial)
        .or_else(|| {
            m47_v1_sorted_keys(&initial, "skill_masters")
                .into_iter()
                .next()
                .map(|key| (key, 0))
        })
        .expect("a skill master");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = m47_v1_open_record(&mut h, "skill_masters", &key);
    h.paint();
    let grid = h
        .app()
        .documents
        .iter()
        .find(|document| document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
        .map(|grid| grid.grid)
        .expect("skills grid");
    let rect = h.widget_rect(grid).expect("skills grid visible");
    let metrics = h.ui().theme_metrics();
    let header = 24;
    let cell_top = rect.y + metrics.field_border.max(0) + header + row as i32 * 24;
    let row_rect = bevel::Rect::new(rect.x + 2, cell_top, (rect.width - 20).max(10), 24);
    let count_row_color = |image: &bevel::testing::Screenshot, color: bevel::Color| -> usize {
        let rgba = [color.r, color.g, color.b, color.a];
        let mut count = 0;
        for y in row_rect.y.max(0)..row_rect.bottom().min(image.height as i32) {
            for x in row_rect.x.max(0)..row_rect.right().min(image.width as i32) {
                if image.pixel(x as u32, y as u32) == rgba {
                    count += 1;
                }
            }
        }
        count
    };
    let scheme = h.ui().scheme().clone();
    h.ui()[grid].set_selected(None);
    let before = h.render();
    let before_inactive = count_row_color(&before, scheme.button_face);
    let before_highlight = count_row_color(&before, scheme.highlight);
    h.ui()[grid].set_selected(Some((row, 0)));
    let after = h.render();
    let unfocused = count_row_color(&after, scheme.button_face);
    let unfocused_highlight = count_row_color(&after, scheme.highlight);
    assert!(
        unfocused > before_inactive + 400,
        "programmatic selection paints the inactive button-face highlight: {before_inactive} -> {unfocused}"
    );
    assert!(
        unfocused_highlight <= before_highlight + 4,
        "an unfocused grid uses the inactive color, not the active highlight"
    );
    h.focus_widget(grid);
    let focused = h.render();
    let focused_highlight = count_row_color(&focused, scheme.highlight);
    assert!(
        focused_highlight > unfocused_highlight + 400,
        "the focused grid paints the active highlight: {unfocused_highlight} -> {focused_highlight}"
    );
}

#[test]
fn fb4_required_spells_modal_shows_existing_slots_with_names_and_icons() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb4 required spells: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb4 required spells: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb4-required-spells");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let (master_key, row, required_id, required_key, required_name) = project
        .tables
        .get("skill_masters")
        .and_then(|masters| {
            masters.iter().find_map(|(key, record)| {
                let Value::List(rows) = record.get("skills")? else {
                    return None;
                };
                rows.iter().enumerate().find_map(|(index, skill)| {
                    let Value::Struct(skill) = skill else {
                        return None;
                    };
                    let Value::List(reqs) = skill.get("skill_requirements")? else {
                        return None;
                    };
                    let (slot, spell_key) =
                        reqs.iter()
                            .enumerate()
                            .find_map(|(slot, value)| match value {
                                Value::Ref(RefValue::Key(key)) if !key.as_str().is_empty() => {
                                    Some((slot, key.clone()))
                                }
                                Value::Ref(RefValue::Dangling(id)) if *id != 0 => project
                                    .lock
                                    .table("spells")
                                    .and_then(|lock| lock.key_of(*id))
                                    .cloned()
                                    .map(|key| (slot, key)),
                                Value::Int(id) if *id != 0 => {
                                    let id = u32::try_from(*id).ok()?;
                                    project
                                        .lock
                                        .table("spells")
                                        .and_then(|lock| lock.key_of(id))
                                        .cloned()
                                        .map(|key| (slot, key))
                                }
                                _ => None,
                            })?;
                    if slot != 0 {
                        return None;
                    }
                    let id = project.lock.table("spells")?.id_of(&spell_key)?;
                    let spell = project.tables.get("spells")?.get(&spell_key)?;
                    let name = match spell.get("name") {
                        Some(Value::Str(name)) => name.clone(),
                        _ => spell_key.to_string(),
                    };
                    Some((key.clone(), index, id, spell_key, name))
                })
            })
        })
        .expect("a skill master skill with a required spell");
    let project_path = project_dir.clone();
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let form = h.app().form;
    {
        let __r = h.ui().form_rect(form).unwrap_or_default();
        h.ui().set_form_bounds(form, __r.x, __r.y, 1024, 768)
    };
    h.paint();
    let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
    let grid = w2_editor(&h, &doc)
        .grids
        .get(&FieldPath::new("skills"))
        .expect("skills grid")
        .grid;
    h.ui()[grid].set_selected(Some((row, 0)));
    h.send(Msg::Editor(EditorMsg::GridSelected {
        doc: doc.clone(),
        path: FieldPath::new("skills"),
        row,
    }));
    h.paint();
    let button = w2_editor(&h, &doc)
        .master_details
        .get(&FieldPath::new("skills"))
        .expect("skills master detail")
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("required spells button");
    h.click_widget(button);
    h.paint();
    h.paint();
    let editor_after = w2_editor(&h, &doc);
    let modal = editor_after
        .ref_list_modal
        .clone()
        .expect("required spells modal");
    assert_eq!(
        modal.draft.first().copied(),
        Some(i64::from(required_id)),
        "existing required spell slot is loaded into the modal"
    );
    let option_index = modal
        .entries
        .iter()
        .position(|entry| entry.id == i64::from(required_id))
        .expect("required spell is in the list entries");
    let option = modal.entries[option_index].clone();
    let required_row = modal
        .rows
        .iter()
        .position(|entry| *entry == option_index)
        .expect("required spell is shown in the list");
    assert_eq!(
        h.ui()[modal.list].item(required_row).caption(),
        required_name,
        "existing required spell shows its name in the list"
    );
    assert_eq!(
        h.ui()[modal.list].item(required_row).is_checked(),
        Some(true),
        "existing required spell is checked"
    );
    assert!(
        option.icon_key.is_some(),
        "the real spell data has an icon for the required spell"
    );
    assert!(
        modal
            .image_indices
            .contains_key(option.icon_key.as_ref().unwrap()),
        "the spell row has an icon in the image list"
    );
    assert_eq!(modal.slots, 4, "the modal offers four required-spell slots");
    save_app_screenshot(&mut h, "fb4-shell-required-spells-1024.png");

    // Uncheck the existing required spell and check another, then OK writes
    // one undoable command and updates the button count.
    h.send(Msg::Editor(EditorMsg::RefListToggle {
        doc: doc.clone(),
        row: required_row,
        checked: false,
    }));
    h.paint();
    assert!(
        h.ui()[modal.list]
            .item(required_row)
            .is_checked()
            .is_some_and(|checked| !checked),
        "unchecking clears the required spell"
    );
    assert!(
        h.ui()[modal.chosen_label]
            .caption()
            .starts_with("Chosen (0 of 4)"),
        "the chosen summary follows the selection"
    );
    let picked_row = (modal.entries.len() > 2).then_some(0).expect("another row");
    let picked_option = modal.entries[modal.rows[picked_row]].clone();
    assert_ne!(picked_option.id, 0);
    h.send(Msg::Editor(EditorMsg::RefListToggle {
        doc: doc.clone(),
        row: picked_row,
        checked: true,
    }));
    h.paint();
    assert!(
        h.ui()[modal.list]
            .item(picked_row)
            .is_checked()
            .is_some_and(|checked| checked),
        "checking selects the spell"
    );
    assert!(
        h.ui()[modal.chosen_label]
            .caption()
            .contains(&picked_option.name),
        "the chosen summary names the chosen spell"
    );
    h.send(Msg::Editor(EditorMsg::RefListResult {
        doc: doc.clone(),
        result: bevel::ModalResult::Ok,
    }));
    h.paint();
    let picked_key = picked_option
        .key
        .clone()
        .expect("the picked spell has a key");
    let expected = Value::List(vec![
        Value::Ref(RefValue::Key(picked_key)),
        Value::Ref(RefValue::None),
        Value::Ref(RefValue::None),
        Value::Ref(RefValue::None),
    ]);
    {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        assert_eq!(
            edit::value_at(
                &open.project,
                &target,
                &FieldPath::new(format!("skills[{row}].skill_requirements"))
            )
            .expect("required spells value"),
            expected,
            "OK writes the removed and added required-spell slots"
        );
    }
    let updated_button = w2_editor(&h, &doc)
        .master_details
        .get(&FieldPath::new("skills"))
        .expect("skills master detail")
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("required spells button");
    assert_eq!(
        h.ui()[updated_button].caption(),
        "Required spells (1)\u{2026}",
        "the button count follows the saved slots"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.paint();
    {
        let open = h.app().open.as_ref().expect("project");
        let target = RecordRef::new("skill_masters", master_key.clone());
        assert_eq!(
            edit::value_at(
                &open.project,
                &target,
                &FieldPath::new(format!("skills[{row}].skill_requirements"))
            )
            .expect("required spells value"),
            Value::List(vec![
                Value::Ref(RefValue::Key(required_key)),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::None),
                Value::Ref(RefValue::None),
            ]),
            "one undo restores the original required spell slots"
        );
    }
    assert_eq!(
        h.ui()[updated_button].caption(),
        "Required spells (1)\u{2026}",
        "undo restores the button count"
    );

    // The same data path works at 1920x1080 for visual review.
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
    {
        let __r = wide.ui().form_rect(wide_form).unwrap_or_default();
        wide.ui()
            .set_form_bounds(wide_form, __r.x, __r.y, 1920, 1080)
    };
    let wide_doc = m47_v1_open_record(&mut wide, "skill_masters", &master_key);
    let wide_grid = w2_editor(&wide, &wide_doc)
        .grids
        .get(&FieldPath::new("skills"))
        .expect("skills grid")
        .grid;
    wide.ui()[wide_grid].set_selected(Some((row, 0)));
    wide.send(Msg::Editor(EditorMsg::GridSelected {
        doc: wide_doc.clone(),
        path: FieldPath::new("skills"),
        row,
    }));
    wide.paint();
    let wide_button = w2_editor(&wide, &wide_doc)
        .master_details
        .get(&FieldPath::new("skills"))
        .expect("skills master detail")
        .detail_lists
        .iter()
        .find(|list| list.field.name == "skill_requirements")
        .map(|list| list.button)
        .expect("required spells button");
    wide.click_widget(wide_button);
    wide.paint();
    wide.paint();
    let wide_modal = w2_editor(&wide, &wide_doc)
        .ref_list_modal
        .clone()
        .expect("required spells modal");
    let wide_option = wide_modal
        .entries
        .iter()
        .position(|entry| entry.id == i64::from(required_id))
        .expect("required spell entry");
    let wide_row = wide_modal
        .rows
        .iter()
        .position(|entry| *entry == wide_option)
        .expect("required spell row");
    assert_eq!(
        wide.ui()[wide_modal.list].item(wide_row).caption(),
        required_name,
        "existing required spell shows its name at 1920x1080"
    );
    save_app_screenshot(&mut wide, "fb4-shell-required-spells-1920.png");
}

// ---------------------------------------------------------------------------
// UX polish: clear skill-master grid headers, distributed widths and dashes
// for empty computed cells (U35).
// ---------------------------------------------------------------------------

fn ux_polish_grid_usable(
    ui: &bevel::Ui<Msg>,
    grid: bevel::Handle<bevel::Grid<Msg>>,
    grid_width: i32,
    grid_height: i32,
) -> i32 {
    let metrics = ui.theme_metrics();
    let border = metrics.field_border.max(0) * 2;
    let inner_h = (grid_height - border).max(0);
    let rows = ui[grid].rows() as i32;
    let vbar = rows * 24 > (inner_h - 24).max(0);
    grid_width
        - border
        - if vbar {
            metrics.scrollbar_size.max(0)
        } else {
            0
        }
}

#[test]
fn ux_polish_skill_master_grid_labels_distribution_and_dashes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_polish_skill_master_grid: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_polish_skill_master_grid: client test data is missing");
        return;
    };
    let temp = TempDir::new("ux-polish-skill-grid");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create config dir");
    let mut project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let template = u1_find_skill_master(&project)
        .and_then(|(key, _)| project.tables.get("skill_masters")?.get(&key).cloned())
        .or_else(|| project.tables["skill_masters"].values().next().cloned())
        .expect("a skill master record");
    let mut empty = template;
    empty.insert("name".into(), Value::Str("Empty Trainer".into()));
    let mut rows: Vec<Value> = match empty.get("skills") {
        Some(Value::List(rows)) => rows.clone(),
        _ => Vec::new(),
    };
    rows.truncate(1);
    if let Some(Value::Struct(fields)) = rows.first_mut() {
        let keys: Vec<String> = fields.keys().cloned().collect();
        for key in keys {
            if key == "skill_requirements" {
                fields.insert(key, Value::List(vec![Value::Ref(RefValue::None); 4]));
            } else if key.ends_with("_requirement")
                || matches!(key.as_str(), "str" | "int" | "wis" | "agi" | "con" | "cha")
            {
                fields.insert(key, Value::Int(0));
            }
        }
    }
    empty.insert("skills".into(), Value::List(rows));
    let empty_key = Key::new("empty_trainer").expect("valid key");
    project.insert_record("skill_masters", empty_key.clone(), empty);
    project
        .save(&NativeFs, &project_dir.to_string_lossy())
        .expect("save test project");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(
                h.wait_for_message(Duration::from_secs(30)),
                "{width}x{height}: project load did not deliver a message"
            );
        }
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
        };
        h.paint();
        let doc = m47_v1_open_record(&mut h, "skill_masters", &empty_key);
        if let Some(grid) = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .and_then(|document| document.editor.as_ref())
            .and_then(|editor| editor.grids.get(&FieldPath::new("skills")))
            .map(|grid| grid.grid)
        {
            h.ui()[grid].set_selected(Some((0, 0)));
        }
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: 0,
        }));
        w2_settle_thumbs(&mut h);
        h.paint();
        h.paint();
        let editor = w2_editor(&h, &doc);
        let grid = editor
            .grids
            .get(&FieldPath::new("skills"))
            .map(|grid| grid.grid)
            .expect("skills grid");
        let captions: Vec<String> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.caption().to_owned())
            .collect();
        assert_eq!(
            captions,
            vec![
                "Spell",
                "Level",
                "Class",
                "Price",
                "Stat requirements",
                "Required spells"
            ],
            "{width}x{height}: clear skill grid column titles"
        );
        let widths: Vec<i32> = h.ui()[grid]
            .columns()
            .iter()
            .map(|column| column.width())
            .collect();
        for (index, caption) in captions.iter().enumerate() {
            let needed = h.ui().text_size(caption, false).width + 14;
            assert!(
                widths[index] >= needed,
                "{width}x{height}: header {caption:?} needs {needed}, has {}",
                widths[index]
            );
        }
        let rect = h.widget_rect(grid).expect("skills grid visible");
        let usable = ux_polish_grid_usable(h.ui(), grid, rect.width, rect.height);
        if width >= 1920 {
            assert_eq!(
                widths.iter().sum::<i32>(),
                usable,
                "1920: spare width is distributed across the grid: {widths:?} in {usable}"
            );
            assert!(
                widths[0] < widths[1..].iter().sum::<i32>(),
                "1920: Spell column does not take all spare width: {widths:?}"
            );
            for col in [4usize, 5] {
                let header = h.ui().text_size(&captions[col], false).width + 14;
                assert!(
                    widths[col] > header + 8,
                    "1920: {col} column shares the spare width: {} <= {header}",
                    widths[col]
                );
            }
        }
        let rows = h.ui()[grid].rows();
        assert!(rows >= 1, "the constructed skill master has a row");
        assert_eq!(
            h.ui()[grid].cell(0, 4),
            "\u{2014}",
            "{width}x{height}: empty stat requirements show a dash"
        );
        assert_eq!(
            h.ui()[grid].cell(0, 5),
            "\u{2014}",
            "{width}x{height}: empty required spells show a dash"
        );
        for row in 0..rows {
            assert!(
                !h.ui()[grid].cell(row, 4).is_empty() && h.ui()[grid].cell(row, 4) != "(none)",
                "{width}x{height}: stat requirements cell is never blank"
            );
            assert!(
                !h.ui()[grid].cell(row, 5).is_empty() && h.ui()[grid].cell(row, 5) != "0",
                "{width}x{height}: required spells cell uses a dash for none"
            );
        }
        let mut visible_labels: Vec<String> = Vec::new();
        for label in h.widgets::<Label>() {
            if h.ui()[label].is_visible() {
                visible_labels.push(h.ui()[label].caption().to_owned());
            }
        }
        assert!(
            visible_labels
                .iter()
                .any(|caption| caption.starts_with("Minimum level")),
            "{width}x{height}: full field label Minimum level is used"
        );
        assert!(
            visible_labels
                .iter()
                .any(|caption| caption.starts_with("Maximum level")),
            "{width}x{height}: full field label Maximum level is used"
        );
        assert!(
            !visible_labels
                .iter()
                .any(|caption| caption.starts_with("Min level") || caption.starts_with("Max level")),
            "{width}x{height}: abbreviated Min/Max level labels are gone"
        );
    }
}

// ---------------------------------------------------------------------------
// W8: Required spells opens a searchable checklist of spells with icons,
// capped at four, sized to content and fitting 1024x768 and 1920x1080.
// ---------------------------------------------------------------------------

fn w8_ref_list_modal(h: &Harness<App>, doc: &DocKey) -> crate::editor::record::RefListModal {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.editor.as_ref())
        .and_then(|editor| editor.ref_list_modal.as_ref())
        .expect("required spells dialog open")
        .clone()
}

#[test]
fn w8_required_spells_dialog_is_searchable_checklist_at_both_sizes() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping w8 required spells dialog: server test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping w8 required spells dialog: client test data is missing");
        return;
    };
    for (width, height) in [(1024i32, 768i32), (1920, 1080)] {
        let label = format!("{width}x{height}");
        let temp = TempDir::new(&format!("w8-required-spells-{width}"));
        let config = temp.path.join("config");
        let project_dir = temp.path.join("project");
        fs::create_dir_all(&config).expect("create test config");
        let project = import_test_project_with_client(&server, &client_dir, &project_dir);
        let (master_key, master_row) = u1_find_skill_master(&project)
            .or_else(|| {
                m47_v1_sorted_keys(&project, "skill_masters")
                    .into_iter()
                    .next()
                    .map(|key| (key, 0))
            })
            .expect("a skill master");
        let _hooks = TestHooks::set(Some(config), Some(project_dir));
        let mut h = Harness::<App>::new(width as u32, height as u32).expect("a GPU adapter");
        while h.app().open.is_none() {
            assert!(
                h.wait_for_message(Duration::from_secs(30)),
                "{label}: project load"
            );
        }
        let form = h.app().form;
        {
            let __r = h.ui().form_rect(form).unwrap_or_default();
            h.ui().set_form_bounds(form, __r.x, __r.y, width, height)
        };
        h.paint();
        let doc = m47_v1_open_record(&mut h, "skill_masters", &master_key);
        let grid = w2_editor(&h, &doc)
            .grids
            .get(&FieldPath::new("skills"))
            .expect("skills grid")
            .grid;
        h.ui()[grid].set_selected(Some((master_row, 0)));
        h.send(Msg::Editor(EditorMsg::GridSelected {
            doc: doc.clone(),
            path: FieldPath::new("skills"),
            row: master_row,
        }));
        h.paint();
        let button = w2_editor(&h, &doc)
            .master_details
            .get(&FieldPath::new("skills"))
            .expect("skills master detail")
            .detail_lists
            .iter()
            .find(|list| list.field.name == "skill_requirements")
            .map(|list| list.button)
            .expect("Required spells button");
        h.click_widget(button);
        h.paint();
        h.paint();
        let modal = w8_ref_list_modal(&h, &doc);
        let filter_rect = h.widget_rect(modal.filter).expect("filter box");
        let list_rect = h.widget_rect(modal.list).expect("spell list");
        let chosen_rect = h.widget_rect(modal.chosen_label).expect("chosen summary");
        assert_eq!(
            h.ui()[modal.filter].placeholder(),
            "Filter spells\u{2026}",
            "{label}: searchable spell filter"
        );
        assert!(
            list_rect.width > 400 && list_rect.height > 150,
            "{label}: spell list fills the dialog: {list_rect:?}"
        );
        assert!(
            filter_rect.x >= 0
                && list_rect.x >= 0
                && list_rect.right() <= width - 8
                && list_rect.bottom() <= height - 8
                && chosen_rect.bottom() <= height - 8,
            "{label}: dialog content fits the window: filter={filter_rect:?} list={list_rect:?} chosen={chosen_rect:?}"
        );
        let all_rows = modal.rows.len();
        assert!(
            all_rows > 4 && h.ui()[modal.list].len() == all_rows,
            "{label}: every spell appears in the checklist ({all_rows})"
        );
        assert!(
            h.ui()[modal.list].item(0).is_checked().is_some(),
            "{label}: spell rows have check boxes for multi-select"
        );
        assert!(
            !modal.image_indices.is_empty() && modal.list_images.len() >= 2,
            "{label}: spell rows carry their icons"
        );
        assert_eq!(modal.slots, 4, "{label}: capped at four spells");
        assert!(
            h.app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .is_some_and(|editor| editor.ref_list_modal.is_some()),
            "{label}: the modal is open"
        );

        // Filter box narrows the checklist.
        h.focus_widget(modal.filter);
        h.type_text("Heal");
        h.paint();
        let filtered = w8_ref_list_modal(&h, &doc);
        assert!(
            !filtered.rows.is_empty() && filtered.rows.len() < all_rows,
            "{label}: filtering narrows the spell list ({} of {all_rows})",
            filtered.rows.len()
        );
        assert!(
            filtered
                .rows
                .iter()
                .all(|row| filtered.entries[*row].name.to_lowercase().contains("heal")),
            "{label}: filtered rows match the search"
        );
        assert_eq!(
            h.ui()[filtered.list].len(),
            filtered.rows.len(),
            "{label}: the visible list follows the filter"
        );
        h.send(Msg::Editor(EditorMsg::RefListFilter {
            doc: doc.clone(),
            text: String::new(),
        }));
        h.paint();
        let restored = w8_ref_list_modal(&h, &doc);
        h.ui()[restored.filter].set_text("");
        h.paint();
        assert_eq!(
            restored.rows.len(),
            all_rows,
            "{label}: clearing the filter restores every spell"
        );

        // Choose four, then a fifth is refused.
        h.send(Msg::Editor(EditorMsg::RefListClear { doc: doc.clone() }));
        h.paint();
        for row in 0..4 {
            h.send(Msg::Editor(EditorMsg::RefListToggle {
                doc: doc.clone(),
                row,
                checked: true,
            }));
            h.paint();
        }
        let four = w8_ref_list_modal(&h, &doc);
        assert_eq!(
            four.draft.iter().filter(|id| **id != 0).count(),
            4,
            "{label}: four spells can be chosen"
        );
        assert!(
            h.ui()[four.chosen_label]
                .caption()
                .starts_with("Chosen (4 of 4):"),
            "{label}: chosen summary shows four of four: {}",
            h.ui()[four.chosen_label].caption()
        );
        h.send(Msg::Editor(EditorMsg::RefListToggle {
            doc: doc.clone(),
            row: 4,
            checked: true,
        }));
        h.paint();
        let still_four = w8_ref_list_modal(&h, &doc);
        assert_eq!(
            still_four.draft.iter().filter(|id| **id != 0).count(),
            4,
            "{label}: a fifth choice is refused"
        );
        assert_eq!(
            h.ui()[still_four.list].item(4).is_checked(),
            Some(false),
            "{label}: the refused row stays unchecked"
        );
        let status = h.app().status;
        let message = h.ui()[status]
            .text(crate::shell::status::MESSAGE)
            .unwrap_or_default()
            .to_owned();
        assert!(
            message.contains("up to 4 spells"),
            "{label}: the refusal explains the limit: {message:?}"
        );
        save_app_screenshot(
            &mut h,
            &format!("w8-editors-required-spells-{width}x{height}.png"),
        );
        // Clear Chosen empties the selection; the dialog closes cleanly.
        h.click_widget(still_four.clear_button);
        h.paint();
        let cleared = w8_ref_list_modal(&h, &doc);
        assert!(
            cleared.draft.iter().all(|id| *id == 0),
            "{label}: Clear Chosen empties the selection"
        );
        h.send(Msg::Editor(EditorMsg::RefListResult {
            doc: doc.clone(),
            result: bevel::ModalResult::Cancel,
        }));
        h.paint();
        assert!(
            h.app()
                .documents
                .iter()
                .find(|document| document.key == doc)
                .and_then(|document| document.editor.as_ref())
                .is_some_and(|editor| editor.ref_list_modal.is_none()),
            "{label}: the dialog closes on Cancel"
        );
        drop(h);
    }
}
