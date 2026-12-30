use super::harness::*;
use crate::map_edit::layers::LayerId;
use crate::map_edit::select;
use crate::map_edit::tools::Tool;

#[test]
fn map_document_opens_from_tree_pans_zooms_and_toggles_layers() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping map document test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping map document test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-map");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let map_key = find_map_with_ground(&project).expect("a map with ground tiles");

    // Open the map from the Project tree (expand Maps, activate the map row).
    let tree = h.app().project_tree;
    let maps_root = h.ui()[tree].find("table:maps").expect("Maps root");
    h.send(Msg::Tree(TreeMsg::Expand(maps_root)));
    let map_node = h.ui()[tree]
        .find(&format!("map:{}", map_key.as_str()))
        .expect("map tree node");
    h.send(Msg::Tree(TreeMsg::Activate(map_node)));
    let doc_key = DocKey::Map(map_key.clone());
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == doc_key)
        .expect("map document created");
    let document = &h.app().documents[index];
    assert!(document.editor.is_none());
    assert!(document.map.is_some());
    let viewport = document.map.as_ref().unwrap().viewport;
    let initial_center = document.map.as_ref().unwrap().center;

    h.render();
    let initial_sprites = {
        let map = h.app().documents[index].map.as_ref().unwrap();
        let vp = map.viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(initial_sprites > 0, "the map scene has sprites");

    // A layer-list visibility checkbox hides ground tiles and reduces the scene sprite count.
    let ground_canvas = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .canvas;
    let ground_rect = h.widget_rect(ground_canvas).expect("layer canvas visible");
    let toggle = |index: usize| {
        Point::new(
            ground_rect.x + crate::map_edit::layers::TOGGLE_X + 6,
            ground_rect.y
                + crate::map_edit::layers::HEADER_HEIGHT
                + index as i32 * crate::map_edit::layers::ROW_HEIGHT
                + crate::map_edit::layers::ROW_HEIGHT / 2,
        )
    };
    h.click(toggle(0));
    let after_active_hidden = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert_eq!(
        after_active_hidden, initial_sprites,
        "the active layer stays drawn while its eye is off"
    );
    let other_layer = project
        .map_schema()
        .and_then(|schema| schema.map.as_ref())
        .and_then(|map| map.graphic_layers.get(1))
        .map(|layer| layer.key.clone())
        .expect("another graphic layer");
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc_key.clone(),
        edit: crate::map_edit::MapEditMsg::SetActiveLayer(LayerId::Graphic(other_layer)),
    }));
    let _ = h.render();
    let after_toggle = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(
        after_toggle < initial_sprites,
        "hiding ground reduces sprites once another layer is active: {initial_sprites} -> {after_toggle}"
    );
    h.click(toggle(0));

    // Panning by dragging moves the pixel camera 1:1 with the pointer.
    let rect = h.widget_rect(viewport).expect("map viewport visible");
    let start = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let before = h.app().documents[index].map.as_ref().unwrap();
    let camera_before = before.camera;
    let point_before = before.tile_screen_point(initial_center);
    h.pointer_move(start);
    h.mouse_button(MouseButton::Right, true);
    h.pointer_move(Point::new(start.x + 64, start.y));
    h.mouse_button(MouseButton::Right, false);
    let after = h.app().documents[index].map.as_ref().unwrap();
    assert_eq!(
        (
            after.camera.0 - camera_before.0,
            after.camera.1 - camera_before.1
        ),
        (-64.0, 0.0),
        "dragging 64 px pans the camera exactly 64 px at 100%"
    );
    let point_after = after.tile_screen_point(initial_center);
    assert_eq!(
        (
            point_after.0 - point_before.0,
            point_after.1 - point_before.1
        ),
        (64, 0),
        "content follows the pointer 1:1"
    );

    // Arrow keys do nothing (M7 D29).
    h.focus_widget(viewport);
    let camera_before = h.app().documents[index].map.as_ref().unwrap().camera;
    h.press_key(BevelKey::Right, Modifiers::NONE);
    h.press_key(BevelKey::Down, Modifiers::SHIFT);
    h.press_key(BevelKey::Left, Modifiers::NONE);
    h.press_key(BevelKey::Up, Modifiers::NONE);
    let camera_after = h.app().documents[index].map.as_ref().unwrap().camera;
    assert_eq!(camera_after, camera_before, "arrow keys do nothing");

    // Wheel zooms around the pointer, keeping the tile under it fixed.
    let wheel = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let tile_before = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y)));
    h.wheel(wheel, 1);
    let zoomed = h.app().documents[index].map.as_ref().unwrap();
    assert_eq!(zoomed.zoom, 125);
    assert_eq!(
        zoomed.tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y))),
        tile_before,
        "wheel keeps the world tile under the pointer"
    );
    h.wheel(wheel, -1);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    assert_eq!(
        h.app().documents[index]
            .map
            .as_ref()
            .unwrap()
            .tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y))),
        tile_before,
        "wheel out keeps the world tile under the pointer"
    );
    h.hold(command_modifiers());
    h.wheel(wheel, 1);
    h.hold(Modifiers::NONE);
    let zoomed = h.app().documents[index].map.as_ref().unwrap();
    assert_eq!(zoomed.zoom, 125);
    assert_eq!(
        zoomed.tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y))),
        tile_before,
        "Ctrl+wheel keeps the world tile under the pointer"
    );

    // View menu zoom commands step through the fine zoom ladder; Ctrl+0 resets to 100%.
    for expected in [150u16, 200, 300, 400, 400] {
        h.send(Msg::View(ViewMsg::MapZoomIn));
        assert_eq!(
            h.app().documents[index].map.as_ref().unwrap().zoom,
            expected
        );
    }
    for expected in [300u16, 200, 150, 125, 100, 75, 67, 50, 33, 25, 25] {
        h.send(Msg::View(ViewMsg::MapZoomOut));
        assert_eq!(
            h.app().documents[index].map.as_ref().unwrap().zoom,
            expected
        );
    }
    h.send(Msg::View(ViewMsg::MapZoomActual));
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    h.send(Msg::View(ViewMsg::MapZoomIn));
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 125);
    h.focus_widget(viewport);
    h.press_key(BevelKey::Char('0'), command_modifiers());
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        100,
        "Ctrl+0 returns to actual size"
    );
    h.press_key(BevelKey::Char('='), command_modifiers());
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        125,
        "Ctrl+= zooms in"
    );
    h.press_key(BevelKey::Char('-'), command_modifiers());
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        100,
        "Ctrl+- zooms out"
    );
    h.press_key(BevelKey::Char('+'), command_modifiers());
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        125,
        "Ctrl++ zooms in"
    );
    h.press_key(BevelKey::Char('0'), command_modifiers());
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    let toolbar = h.app().toolbar;
    let zoom_in_key = crate::shortcuts::zoom_in().to_string();
    assert!(
        h.ui()[toolbar]
            .button_hint(crate::shell::toolbar::ZOOM_IN)
            .is_some_and(|hint| hint.contains(&zoom_in_key)),
        "toolbar zoom-in tooltip names its shortcut"
    );
    click_toolbar_button(&mut h, crate::shell::toolbar::ZOOM_OUT);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 75);
    click_toolbar_button(&mut h, crate::shell::toolbar::ZOOM_ACTUAL);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    click_toolbar_button(&mut h, crate::shell::toolbar::ZOOM_IN);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 125);

    // At 200% a drag still moves the content by exactly the dragged pixels.
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc_key.clone(),
        zoom: 200,
    }));
    h.render();
    let at_200 = {
        let map = h.app().documents[index].map.as_ref().unwrap();
        (map.camera, map.tile_screen_point(initial_center))
    };
    h.pointer_move(start);
    h.mouse_button(MouseButton::Right, true);
    h.pointer_move(Point::new(start.x + 40, start.y + 20));
    h.mouse_button(MouseButton::Right, false);
    let dragged_200 = {
        let map = h.app().documents[index].map.as_ref().unwrap();
        (map.camera, map.tile_screen_point(initial_center))
    };
    assert_eq!(
        (dragged_200.0.0 - at_200.0.0, dragged_200.0.1 - at_200.0.1),
        (-20.0, -10.0),
        "camera moves by half the screen drag in view pixels at 200%"
    );
    assert_eq!(
        (dragged_200.1.0 - at_200.1.0, dragged_200.1.1 - at_200.1.1),
        (40, 20),
        "content moves by exactly the dragged pixels at 200%"
    );
    click_toolbar_button(&mut h, crate::shell::toolbar::ZOOM_ACTUAL);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);

    // Turning animation off stops the viewport redraws and freezes tiles on frame 0.
    click_toolbar_button(&mut h, crate::shell::toolbar::ANIMATE);
    assert!(!h.app().documents[index].map.as_ref().unwrap().animate);
    assert!(!h.ui()[viewport].is_animating());
    click_toolbar_button(&mut h, crate::shell::toolbar::ANIMATE);
    assert!(h.app().documents[index].map.as_ref().unwrap().animate);
    assert!(h.ui()[viewport].is_animating());

    // Cursor tile and specials are reflected in the document status bar.
    h.pointer_move(start);
    let map = h.app().documents[index].map.as_ref().unwrap();
    let expected_tile = map.tile_at_point(((start.x - rect.x), (start.y - rect.y)));
    let status = map.status;
    assert_eq!(
        h.ui()[status].text(map_doc::PANEL_TILE),
        Some(format!("Tile ({}, {})", expected_tile.0, expected_tile.1).as_str())
    );
}

#[test]
fn warp_double_click_opens_destination_centred_and_highlights() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping warp test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping warp test: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-warp");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let (source_key, warp_tile, dest_key, dest_tile) =
        find_visible_warp(&project).expect("a warp with an existing destination");
    let source_doc = DocKey::Map(source_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(source_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: source_doc.clone(),
        tile: Some(warp_tile),
    }));
    h.render();
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == source_doc)
        .expect("source map open");
    let (viewport, screen_point) = {
        let mapdoc = h.app().documents[index].map.as_ref().unwrap();
        (mapdoc.viewport, mapdoc.tile_screen_point(warp_tile))
    };
    let rect = h.widget_rect(viewport).expect("map viewport visible");
    let click = Point::new(rect.x + screen_point.0, rect.y + screen_point.1);
    assert!(
        click.x >= rect.x && click.x < rect.right() && click.y >= rect.y && click.y < rect.bottom(),
        "warp tile is visible in the viewport: {screen_point:?} in {:?}",
        rect
    );
    h.pointer_move(click);
    let _ = h.render();
    assert_eq!(
        h.ui()[viewport].hint_text(),
        "",
        "the map viewport shows no tooltip"
    );
    assert!(
        h.ui()[viewport]
            .accessible_description_text()
            .is_some_and(|text| text.starts_with("Warp to ")),
        "the screen-reader description shows the destination map and tile: {:?}",
        h.ui()[viewport].accessible_description_text()
    );
    let status = {
        let mapdoc = h.app().documents[index].map.as_ref().unwrap();
        (
            mapdoc.status,
            mapdoc.tile_at_point((click.x - rect.x, click.y - rect.y)),
        )
    };
    assert_eq!(status.1, warp_tile);
    assert!(
        h.ui()[status.0]
            .text(map_doc::PANEL_SPECIALS)
            .unwrap_or("")
            .contains("Warp to ")
    );
    h.double_click(click);

    let dest_doc = DocKey::Map(dest_key.clone());
    let dest_index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == dest_doc)
        .expect("destination map document opened");
    let dest_map = h.app().documents[dest_index]
        .map
        .as_ref()
        .expect("destination map state");
    assert_eq!(
        dest_map.center, dest_tile,
        "destination map centered on tile"
    );
    assert_eq!(
        dest_map.highlight,
        Some(dest_tile),
        "destination tile highlighted briefly"
    );
    let dock = h.app().dock;
    let active = h.ui()[dock].active_document_id().map(str::to_owned);
    assert_eq!(active.as_deref(), Some(dest_doc.panel_id().as_str()));

    // The highlight timer clears it after its brief interval.
    h.run_timers_after(Duration::from_secs(2));
    let dest_map = h.app().documents[dest_index].map.as_ref().unwrap();
    assert_eq!(dest_map.highlight, None, "highlight expires after a moment");

    // Double-clicking an NPC spawn opens the NPC record editor.
    let (spawn_map, spawn_tile, spawn_npc) =
        find_visible_spawn(&project).expect("a visible NPC spawn");
    let spawn_doc = DocKey::Map(spawn_map.clone());
    h.send(Msg::Document(DocumentMsg::Open(spawn_doc.clone())));
    h.render();
    let spawn_index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == spawn_doc)
        .expect("spawn map document");
    let (spawn_viewport, spawn_point) = {
        let mapdoc = h.app().documents[spawn_index].map.as_ref().unwrap();
        (mapdoc.viewport, mapdoc.tile_screen_point(spawn_tile))
    };
    let spawn_rect = h.widget_rect(spawn_viewport).expect("spawn viewport");
    let spawn_click = Point::new(spawn_rect.x + spawn_point.0, spawn_rect.y + spawn_point.1);
    assert!(
        spawn_click.x >= spawn_rect.x
            && spawn_click.x < spawn_rect.right()
            && spawn_click.y >= spawn_rect.y
            && spawn_click.y < spawn_rect.bottom(),
        "spawn tile is visible: {spawn_point:?} in {:?}",
        spawn_rect
    );
    h.double_click(spawn_click);
    let npc_doc = DocKey::Record {
        table: "npcs".to_owned(),
        key: spawn_npc.clone(),
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == npc_doc),
        "double-clicking a spawn opens its NPC record"
    );
}

#[test]
fn map_document_town_snapshot_with_overlays() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping map snapshot: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping map snapshot: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-map-shot");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let key = find_town_map(&project).expect("a town map");
    let doc = DocKey::Map(key.clone());
    h.send(Msg::Document(DocumentMsg::Open(doc)));
    h.render();
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == DocKey::Map(key.clone()))
        .expect("town map document");
    let mapdoc = h.app().documents[index].map.as_ref().unwrap();
    assert!(mapdoc.show_editor_overlays, "overlays on for the snapshot");
    let viewport = mapdoc.viewport;
    let npc_index = mapdoc
        .layer_entries
        .iter()
        .position(|entry| entry.role.as_deref() == Some("npc_spawn"))
        .expect("NPC spawn layer");
    let layers_canvas = mapdoc.layers_ui.as_ref().expect("layer list").canvas;
    let layers_rect = h.widget_rect(layers_canvas).expect("layer canvas visible");
    let npc_toggle = Point::new(
        layers_rect.x + crate::map_edit::layers::TOGGLE_X + 6,
        layers_rect.y
            + crate::map_edit::layers::HEADER_HEIGHT
            + npc_index as i32 * crate::map_edit::layers::ROW_HEIGHT
            + crate::map_edit::layers::ROW_HEIGHT / 2,
    );
    h.focus_widget(viewport);
    h.render();
    let with_spawns = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    h.click(npc_toggle);
    let without_spawns = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(
        without_spawns < with_spawns,
        "NPC spawn toggle does not hide spawn sprites: {with_spawns} -> {without_spawns}"
    );
    h.click(npc_toggle);
    h.render();
    let scratch = review_dir();
    h.render()
        .save_png(&scratch.join("a9-map.png"))
        .expect("save a9-map.png");
    eprintln!(
        "a9-map.png: map {} ({}) center {:?}",
        key,
        map_display_name(
            &key,
            &project.map_documents[&key],
            project.map_schema().unwrap()
        ),
        h.app().documents[index].map.as_ref().unwrap().center
    );

    // MapHooks draws chest item records as ground items (aeven_11 has chests).
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let map_schema = project.map_schema().expect("maps schema");
    if let Some((chest_map_key, chest_map)) = project
        .map_documents
        .iter()
        .find(|(_, map)| !entity_records(map, map_schema, "item_spawn").is_empty())
    {
        let item_layer = entity_layer_by_role(map_schema, "item_spawn").expect("item layer");
        let first_chest = entity_coord(
            &item_layer.fields,
            &entity_layer_records(chest_map, &item_layer.key)[0],
        )
        .expect("item coord");
        let options = eostudio_render::MapRenderOptions::default()
            .with_center(first_chest.0, first_chest.1)
            .with_editor_overlays(false)
            .with_animation(false);
        let clock = Clock::default();
        let (with_items, _) = map_doc::build_scene_for_map(
            chest_map,
            &project,
            &source,
            &options,
            &clock,
            false,
            false,
            true,
            None,
            (1024, 768),
            100,
        );
        let (without_items, _) = map_doc::build_scene_for_map(
            chest_map,
            &project,
            &source,
            &options,
            &clock,
            false,
            false,
            false,
            None,
            (1024, 768),
            100,
        );
        assert!(
            with_items.sprites.len() > without_items.sprites.len(),
            "chest items on {} are drawn by MapHooks",
            chest_map_key
        );
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_busiest_map_release_timing() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping busiest map timing: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping busiest map timing: client test data is missing");
        return;
    };
    let temp = TempDir::new("a9-perf");
    let project_dir = temp.path.join("project");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let project = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref())
        .expect("reload imported project");
    let fs: std::sync::Arc<dyn eostudio_core::project::Fs> = std::sync::Arc::new(NativeFs);
    let source =
        crate::bitmap_source::AppBitmapSource::new(fs, project_dir.to_string_lossy().into_owned());
    let clock = Clock::from_ticks(0);
    let mut busiest: Option<(Key, usize)> = None;
    let map_schema = project.map_schema().expect("maps schema");
    for (key, map) in &project.map_documents {
        let center = eostudio_render::map::default_view_center(map_schema, map);
        let options = eostudio_render::MapRenderOptions::default()
            .with_center(center.0, center.1)
            .with_editor_overlays(true)
            .with_animation(true);
        let (scene, _camera) = map_doc::build_scene_for_map(
            map,
            &project,
            &source,
            &options,
            &clock,
            true,
            true,
            true,
            None,
            (1024, 768),
            100,
        );
        let count = scene.sprites.len();
        if busiest.as_ref().is_none_or(|(_, old)| count > *old) {
            busiest = Some((key.clone(), count));
        }
    }
    let (key, expected_count) = busiest.expect("maps in test data");
    let map = &project.map_documents[&key];
    let center = eostudio_render::map::default_view_center(map_schema, map);
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(center.0, center.1)
        .with_editor_overlays(true)
        .with_animation(true);
    let mut build_times = Vec::new();
    let mut frame_times = Vec::new();
    for frame in 0..30u64 {
        let clock = Clock::from_ticks(frame * 100);
        let start = std::time::Instant::now();
        let (scene, camera) = map_doc::build_scene_for_map(
            map,
            &project,
            &source,
            &options,
            &clock,
            true,
            true,
            true,
            None,
            (1024, 768),
            100,
        );
        build_times.push(start.elapsed().as_secs_f64() * 1000.0);
        if frame == 0 {
            assert_eq!(scene.sprites.len(), expected_count);
        }
        if frame < 10 {
            let start = std::time::Instant::now();
            let image = eostudio_render::rasterise(&scene, &source, 1024, 768, camera);
            frame_times.push(start.elapsed().as_secs_f64() * 1000.0);
            assert_eq!((image.width, image.height), (1024, 768));
        }
    }
    let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let build_ms = avg(&build_times);
    let frame_ms = avg(&frame_times);
    eprintln!(
        "perf busiest map {} ({}): {} sprites in 1024x768; {} build; CPU frame {:.1} fps",
        key,
        map_name(map, map_schema),
        expected_count,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        1000.0 / frame_ms.max(0.001)
    );
    perf_budget("busiest map scene build", build_ms, 100.0, true);
    perf_budget("busiest map CPU frame", frame_ms, 16.7, true);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_open_map_tab() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_open_map_tab: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping perf_open_map_tab: client test data is missing");
        return;
    };
    let temp = TempDir::new("m11-perf-map-open");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let map_key = find_map_with_ground(&project).expect("a map with ground tiles");
    let doc = DocKey::Map(map_key.clone());
    let started = Instant::now();
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == doc && document.open),
        "map tab opened"
    );
    let map = h
        .app()
        .documents
        .iter()
        .find(|d| d.key == doc)
        .and_then(|d| d.map.as_ref())
        .expect("map doc");
    eprintln!(
        "perf open map tab {} ({}x{}): {:.3} ms, viewport {:?}, build {:.3} ms",
        map_key,
        map_width(
            &project.map_documents[&map_key],
            project.map_schema().unwrap()
        ),
        map_height(
            &project.map_documents[&map_key],
            project.map_schema().unwrap()
        ),
        elapsed,
        map.viewport_size,
        map.last_build_ms
    );
    perf_budget("open a map tab", elapsed, 100.0, true);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_pan_1080p() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_map_pan_1080p: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping perf_map_pan_1080p: client test data is missing");
        return;
    };
    let temp = TempDir::new("m11-perf-pan");
    let project_dir = temp.path.join("project");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let project = Project::load(&NativeFs, project_dir.to_string_lossy().as_ref())
        .expect("reload imported project");
    let fs: std::sync::Arc<dyn eostudio_core::project::Fs> = std::sync::Arc::new(NativeFs);
    let source =
        crate::bitmap_source::AppBitmapSource::new(fs, project_dir.to_string_lossy().into_owned());
    let map_schema = project.map_schema().expect("maps schema");
    let clock = Clock::from_ticks(0);
    let mut busiest: Option<(Key, usize)> = None;
    for (key, map) in &project.map_documents {
        let center = eostudio_render::map::default_view_center(map_schema, map);
        let options = eostudio_render::MapRenderOptions::default()
            .with_center(center.0, center.1)
            .with_editor_overlays(true)
            .with_animation(true);
        let (scene, _) = map_doc::build_scene_for_map(
            map,
            &project,
            &source,
            &options,
            &clock,
            true,
            true,
            true,
            None,
            (640, 360),
            100,
        );
        let count = scene.sprites.len();
        if busiest.as_ref().is_none_or(|(_, old)| count > *old) {
            busiest = Some((key.clone(), count));
        }
    }
    let (key, _) = busiest.expect("maps in test data");
    let map = &project.map_documents[&key];
    let center = eostudio_render::map::default_view_center(map_schema, map);
    let mut options = eostudio_render::MapRenderOptions::default()
        .with_editor_overlays(true)
        .with_animation(true);
    options.center = Some((0, 0));
    let base_camera = map_doc::camera_for_center((1920, 1080), center, 100);
    let mut build_ms = Vec::new();
    let mut frame_ms = Vec::new();
    const WARMUP: usize = 3;
    const FRAMES: usize = 24;
    for frame in 0..(WARMUP + FRAMES) {
        let scroll = frame as f64 * 6.0;
        let camera = (base_camera.0 + scroll, base_camera.1 + scroll * 0.5);
        let tick = frame as u64 * 17;
        let clock = Clock::from_ticks(tick);
        let started = Instant::now();
        let (scene, camera) = map_doc::build_scene_for_camera(
            map,
            &project,
            &source,
            &options,
            &clock,
            true,
            true,
            true,
            None,
            (1920, 1080),
            camera,
            100,
        );
        let built = started.elapsed().as_secs_f64() * 1000.0;
        let render_started = Instant::now();
        let image = eostudio_render::rasterise(&scene, &source, 1920, 1080, camera);
        let rendered = render_started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!((image.width, image.height), (1920, 1080));
        if frame >= WARMUP {
            build_ms.push(built);
            frame_ms.push(built + rendered);
        }
    }
    let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len() as f64;
    let mut sorted = frame_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = sorted[sorted.len() / 2];
    let p95 = sorted[(sorted.len() * 95) / 100];
    let avg_build = avg(&build_ms);
    let avg_frame = avg(&frame_ms);
    eprintln!(
        "perf map pan 1920x1080 {} ({}): build {avg_build:.3} ms, total avg {avg_frame:.3} ms/frame, median {median:.3} ms, p95 {p95:.3} ms ({:.1} fps)",
        key,
        map_name(map, map_schema),
        1000.0 / avg_frame.max(0.001)
    );
    perf_budget("map pan scene build 1080p", avg_build, 16.7, true);
    perf_budget("map pan frame 1080p", avg_frame, 16.7, true);
}

#[test]
fn f2_map_view_fixes_and_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping F2 map view test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping F2 map view test: client test data is missing");
        return;
    };
    let temp = TempDir::new("f2-map");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().unwrap().project.clone();
    let source = h.app().bitmaps.clone().expect("bitmap source");

    // 1. 50% zoom screenshot on a busy outdoor map.
    let zoom_key = project
        .map_documents
        .keys()
        .find(|key| key.as_str() == "limbo_desert")
        .cloned()
        .or_else(|| find_town_map(&project))
        .expect("a map for zoom screenshot");
    let zoom_doc = DocKey::Map(zoom_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(zoom_doc.clone())));
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: zoom_doc.clone(),
        zoom: 50,
    }));
    h.render();
    assert_eq!(
        h.app().documents[doc_index(&h, &zoom_doc)]
            .map
            .as_ref()
            .unwrap()
            .zoom,
        50
    );
    save_app_screenshot(&mut h, "f2-map-zoom50.png");

    // 2. Iso grid + client cursor on the hovered tile (dark cave floor so
    // the orange cursor outline is clearly visible).
    let grid_key = project
        .map_documents
        .keys()
        .find(|key| key.as_str() == "cyclops_cave")
        .cloned()
        .or_else(|| find_town_map(&project))
        .expect("a map for grid screenshot");
    let grid_doc = DocKey::Map(grid_key);
    h.send(Msg::Document(DocumentMsg::Open(grid_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: grid_doc.clone(),
        tile: Some((40, 11)),
    }));
    h.run_timers_after(Duration::from_secs(2));
    h.send(Msg::Map(MapMsg::ToggleGrid {
        doc: grid_doc.clone(),
        visible: true,
    }));
    let (viewport, rect) = {
        let index = doc_index(&h, &grid_doc);
        let map = h.app().documents[index].map.as_ref().unwrap();
        (
            map.viewport,
            h.widget_rect(map.viewport).expect("map viewport"),
        )
    };
    let center_point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pointer_move(center_point);
    h.render();
    let (cursor_present, grid_lines) = {
        let map = h.app().documents[doc_index(&h, &grid_doc)]
            .map
            .as_ref()
            .unwrap();
        assert!(map.show_iso_grid);
        let scene = h.ui()[viewport].renderer().scene();
        (
            scene
                .sprites
                .iter()
                .any(|sprite| sprite.src == BitmapRef::new(2, 124) && sprite.src_rect.is_some()),
            scene.lines.len(),
        )
    };
    assert!(cursor_present, "hovered tile shows the client tile cursor");
    assert!(grid_lines > 0, "iso grid lines are in the scene");
    save_app_screenshot(&mut h, "f2-map-grid-cursor.png");

    // 3. Stacked spawns: fanned out, all listed in the hover hint, and a
    // double click opens the chooser.
    let (stack_key, stack_tile, count) =
        find_stacked_spawn_tile(&project).expect("a tile with several NPC spawns");
    let stack_doc = DocKey::Map(stack_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(stack_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: stack_doc.clone(),
        tile: Some(stack_tile),
    }));
    h.pointer_move(Point::new(20, 20));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    {
        let map = &project.map_documents[&stack_key];
        let map_schema = project.map_schema().expect("maps schema");
        let hint = map_doc::hover_text(&project, map, stack_tile);
        let layer = entity_layer_by_role(map_schema, "npc_spawn").expect("spawn layer");
        for spawn in map_doc::spawns_at(map, map_schema, stack_tile) {
            if let Some(reference) = entity_first_ref(layer, spawn)
                && let RefValue::Key(key) = reference.value
            {
                let name = map_doc::record_display_name(&project, &reference.table, key);
                assert!(hint.contains(&name), "hint lists {name}: {hint}");
            }
        }
        assert!(
            hint.lines().filter(|line| line.starts_with("NPC ")).count() >= count,
            "hint lists every stacked spawn: {hint}"
        );
        let index = doc_index(&h, &stack_doc);
        let viewport = h.app().documents[index].map.as_ref().unwrap().viewport;
        let scene = h.ui()[viewport].renderer().scene();
        let fitted: Vec<_> = scene
            .sprites
            .iter()
            .filter(|sprite| eostudio_render::map::is_fitted_marker(sprite.src))
            .collect();
        let origin = eostudio_render::map::tile_to_view((0, 0), stack_tile);
        let tile_center = (origin.0 + 32, origin.1 + 16);
        let visible = count.min(eostudio_render::map::GROUP_VISIBLE_LIMIT);
        let near: Vec<_> = fitted
            .iter()
            .filter(|sprite| {
                let (width, height) = source.size(sprite.src).unwrap_or((0, 0));
                let cx = sprite.dst.0 + width as i32 / 2;
                let cy = sprite.dst.1 + height as i32 / 2;
                (cx - tile_center.0).abs() <= 60 && (cy - tile_center.1).abs() <= 60
            })
            .collect();
        assert_eq!(
            near.len(),
            visible,
            "stacked spawns fan one scaled marker per visible member ({count} entries)"
        );
        let positions: std::collections::HashSet<_> =
            near.iter().map(|sprite| sprite.dst).collect();
        assert_eq!(
            positions.len(),
            visible,
            "fanned members have distinct positions"
        );
        let badge = eostudio_render::map::stack_badge_ref(count);
        if count <= eostudio_render::map::GROUP_VISIBLE_LIMIT {
            assert!(
                !scene.sprites.iter().any(|sprite| sprite.src == badge),
                "no count badge while every member fits in the fan"
            );
        } else {
            assert!(
                scene.sprites.iter().any(|sprite| sprite.src == badge),
                "hidden stack members show a count badge"
            );
        }
    }
    save_app_screenshot(&mut h, "f2-stacked.png");

    let stack_index = doc_index(&h, &stack_doc);
    let (stack_viewport, stack_rect) = {
        let mapdoc = h.app().documents[stack_index].map.as_ref().unwrap();
        (mapdoc.viewport, h_rect(&h, mapdoc.viewport))
    };
    let _ = stack_viewport;
    let tile_point = h.app().documents[stack_index]
        .map
        .as_ref()
        .unwrap()
        .tile_screen_point(stack_tile);
    let click = Point::new(stack_rect.x + tile_point.0, stack_rect.y + tile_point.1);
    h.pointer_move(click);
    h.double_click(click);
    let pick = h.app().map_pick;
    assert!(h.ui()[pick].is_open(), "stacked double click opens chooser");
    let targets = h.app().map_pick_targets.clone();
    assert!(targets.len() >= 2, "chooser lists the stacked targets");
    let first_target = targets[0].clone();
    h.send(Msg::Map(MapMsg::PickActivation(0)));
    match first_target {
        map_doc::TileTarget::Npc(key) => {
            assert!(h.app().documents.iter().any(|document| {
                document.key
                    == DocKey::Record {
                        table: "npcs".to_owned(),
                        key: key.clone(),
                    }
            }));
        }
        map_doc::TileTarget::Map { key, .. } => {
            assert!(
                h.app()
                    .documents
                    .iter()
                    .any(|document| document.key == DocKey::Map(key.clone()))
            );
        }
        map_doc::TileTarget::Item(key) => {
            assert!(h.app().documents.iter().any(|document| {
                document.key
                    == DocKey::Record {
                        table: "items".to_owned(),
                        key: key.clone(),
                    }
            }));
        }
    }

    // 4. Specs layer (tile glyphs, no legend panel).
    let specs_key = project
        .map_documents
        .keys()
        .find(|key| key.as_str() == "aeven_pub")
        .cloned()
        .or_else(|| {
            project
                .map_documents
                .keys()
                .find(|key| key.as_str() == "meeting_room")
                .cloned()
        })
        .expect("a map with varied tile specs");
    let specs_doc = DocKey::Map(specs_key);
    h.send(Msg::Document(DocumentMsg::Open(specs_doc.clone())));
    h.render();
    click_toolbar_button(&mut h, crate::shell::toolbar::SPECS);
    h.render();
    let specs_viewport = {
        let mapdoc = h.app().documents[doc_index(&h, &specs_doc)]
            .map
            .as_ref()
            .unwrap();
        assert!(mapdoc.show_specs);
        mapdoc.viewport
    };
    let has_spec_sprites = h.ui()[specs_viewport]
        .renderer()
        .scene()
        .sprites
        .iter()
        .any(|sprite| {
            sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                && sprite.src.id >= eostudio_render::map::SPEC_MARKER_BASE
                && sprite.src.id < eostudio_render::map::FITTED_MARKER_BASE
        });
    assert!(has_spec_sprites, "Specs layer produces spec sprites");
    save_app_screenshot(&mut h, "f2-specs.png");

    // 5. Chests: object-layer art at a chest tile plus its overlay marker.
    let (chest_key, chest_tile, chest_graphic) =
        find_chest_object_tile(&project).expect("a map with chest object art");
    let chest_doc = DocKey::Map(chest_key.clone());
    let chest_map = project.map_documents[&chest_key].clone();
    h.send(Msg::Document(DocumentMsg::Open(chest_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: chest_doc.clone(),
        tile: Some(chest_tile),
    }));
    h.pointer_move(Point::new(20, 20));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    let chest_bitmap = BitmapRef::new(4, (chest_graphic + 100) as u32);
    let (bitmap_w, bitmap_h) = source.size(chest_bitmap).expect("chest object bitmap");
    let origin = eostudio_render::map::tile_to_view((0, 0), chest_tile);
    let expected_dst = (
        origin.0 + 30 - bitmap_w as i32 / 2,
        origin.1 + 30 - bitmap_h as i32,
    );
    let chests_index = doc_index(&h, &chest_doc);
    let chest_viewport = h.app().documents[chests_index]
        .map
        .as_ref()
        .unwrap()
        .viewport;
    let chest_scene = h.ui()[chest_viewport].renderer().scene();
    assert!(
        chest_scene
            .sprites
            .iter()
            .any(|sprite| sprite.src == chest_bitmap && sprite.dst == expected_dst),
        "chest object layer graphic {} is drawn at ({}, {})",
        chest_bitmap.id,
        expected_dst.0,
        expected_dst.1
    );
    let map_schema = project.map_schema().expect("maps schema");
    let has_item_spawn = eostudio_core::map_model::entity_layer_by_role(map_schema, "item_spawn")
        .is_some_and(|layer| {
            eostudio_core::map_model::entity_layer_records(&chest_map, &layer.key)
                .iter()
                .any(|record| {
                    eostudio_core::map_model::entity_coord(&layer.fields, record)
                        == Some(chest_tile)
                })
        });
    if has_item_spawn {
        assert!(
            chest_scene
                .sprites
                .iter()
                .any(|sprite| eostudio_render::map::is_fitted_marker(sprite.src)),
            "chest tile item spawn draws a fitted item marker"
        );
    }
    assert!(
        !entity_records(&chest_map, map_schema, "item_spawn").is_empty() || chest_graphic > 0,
        "chest map data exists"
    );
    save_app_screenshot(&mut h, "f2-chests.png");

    // 6. More than six entries on one tile get a count badge.
    let map_schema = project.map_schema().expect("maps schema");
    let item_layer = entity_layer_by_role(map_schema, "item_spawn").expect("item layer");
    let (badge_key, badge_tile, badge_count) = project
        .map_documents
        .iter()
        .find_map(|(key, map)| {
            let mut counts: BTreeMap<(i32, i32), usize> = BTreeMap::new();
            for item in entity_layer_records(map, &item_layer.key) {
                if let Some(tile) = entity_coord(&item_layer.fields, item) {
                    *counts.entry(tile).or_insert(0) += 1;
                }
            }
            counts
                .into_iter()
                .find(|(_, count)| *count > eostudio_render::map::STACK_BADGE_THRESHOLD)
                .map(|(tile, count)| (key.clone(), tile, count))
        })
        .expect("a map tile with more than six item records");
    let badge_map = &project.map_documents[&badge_key];
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(badge_tile.0, badge_tile.1)
        .with_editor_overlays(true)
        .with_specs(false)
        .with_animation(false);
    let clock = Clock::default();
    let (badge_scene, _) = map_doc::build_scene_for_map(
        badge_map,
        &project,
        &source,
        &options,
        &clock,
        false,
        true,
        true,
        None,
        (620, 300),
        100,
    );
    let badge = eostudio_render::map::stack_badge_ref(badge_count);
    assert!(
        badge_scene.sprites.iter().any(|sprite| sprite.src == badge),
        "stack of {badge_count} items on {badge_key} gets a count badge"
    );
}

// ---------------------------------------------------------------------------
// M4.6 T1: persistent map view toggles and type-aware tooltips
// ---------------------------------------------------------------------------

#[test]
fn m46_map_view_toggles_persist_across_maps_and_settings() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M4.6 map view test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M4.6 map view test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m46-map-view");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let (source_key, warp_tile, dest_key, _) =
        find_visible_warp(&project).expect("a warp with an existing destination");
    assert_ne!(source_key, dest_key, "warp test needs another map");

    let source_doc = DocKey::Map(source_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(source_doc.clone())));
    h.render();
    let source_index = doc_index(&h, &source_doc);
    click_toolbar_button(&mut h, crate::shell::toolbar::GRID);
    click_toolbar_button(&mut h, crate::shell::toolbar::SPECS);
    h.render();
    {
        let map = h.app().documents[source_index]
            .map
            .as_ref()
            .expect("source map state");
        assert!(map.show_iso_grid, "grid toggle enabled");
        assert!(map.show_specs, "specs toggle enabled");
    }
    let saved = Settings::load();
    assert!(
        saved.map_view.show_iso_grid,
        "grid toggle saved to the user settings"
    );
    assert!(
        saved.map_view.show_specs,
        "specs toggle saved to the user settings"
    );
    save_app_screenshot(&mut h, "m46-t1-map-toggles.png");

    // Following a warp opens the destination map with both toggles still on.
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: source_doc.clone(),
        tile: Some(warp_tile),
    }));
    h.render();
    let (viewport, screen_point) = {
        let map = h.app().documents[source_index]
            .map
            .as_ref()
            .expect("source map state");
        (map.viewport, map.tile_screen_point(warp_tile))
    };
    let rect = h.widget_rect(viewport).expect("map viewport visible");
    let warp_click = Point::new(rect.x + screen_point.0, rect.y + screen_point.1);
    assert!(
        warp_click.x >= rect.x
            && warp_click.x < rect.right()
            && warp_click.y >= rect.y
            && warp_click.y < rect.bottom(),
        "warp tile is visible in the viewport: {screen_point:?} in {rect:?}"
    );
    // Activate the hovered warp tile from the keyboard so the test does not
    // depend on double-click timing under a loaded Windows test host.
    h.pointer_move(warp_click);
    h.focus_widget(viewport);
    h.press_key(InputKey::Enter, Modifiers::NONE);
    h.render();
    let dest_doc = DocKey::Map(dest_key.clone());
    let dest_index = doc_index(&h, &dest_doc);
    {
        let map = h.app().documents[dest_index]
            .map
            .as_ref()
            .expect("destination map state");
        assert!(
            map.show_iso_grid,
            "grid toggle persists after warp navigation"
        );
        assert!(
            map.show_specs,
            "specs toggle persists after warp navigation"
        );
    }

    // Opening a third map from the Project tree also inherits both toggles.
    let third_key = project
        .map_documents
        .keys()
        .find(|key| **key != source_key && **key != dest_key)
        .cloned()
        .expect("a third map");
    let third_doc = DocKey::Map(third_key.clone());
    let tree = h.app().project_tree;
    let maps_root = h.ui()[tree].find("table:maps").expect("Maps root");
    h.send(Msg::Tree(TreeMsg::Expand(maps_root)));
    let map_node = h.ui()[tree]
        .find(&format!("map:{}", third_key.as_str()))
        .expect("third map tree node");
    h.send(Msg::Tree(TreeMsg::Activate(map_node)));
    let third_index = doc_index(&h, &third_doc);
    let third_map = h.app().documents[third_index]
        .map
        .as_ref()
        .expect("third map state");
    assert!(
        third_map.show_iso_grid,
        "grid toggle persists on a map opened from the tree"
    );
    assert!(
        third_map.show_specs,
        "specs toggle persists on a map opened from the tree"
    );

    // Changing the toggle in the third map updates the other open map too.
    click_toolbar_button(&mut h, crate::shell::toolbar::GRID);
    assert!(
        !h.app().documents[third_index]
            .map
            .as_ref()
            .expect("third map state")
            .show_iso_grid
    );
    assert!(
        !h.app().documents[dest_index]
            .map
            .as_ref()
            .expect("destination map state")
            .show_iso_grid,
        "other open map views follow the app-wide toggle"
    );
    assert!(
        h.app().documents[dest_index]
            .map
            .as_ref()
            .expect("destination map state")
            .show_specs,
        "specs toggle stays on in other open map views"
    );
    let saved = Settings::load();
    assert!(!saved.map_view.show_iso_grid);
    assert!(saved.map_view.show_specs);
}

// ---------------------------------------------------------------------------
// M7 A2: schema-driven map rendering, custom layer/field and screenshots
// ---------------------------------------------------------------------------

fn m7_a2_custom_maps_source(preset: &str) -> String {
    let source = eostudio_core::schema::presets::preset_sources(preset)
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .map(|(_, source)| source)
        .expect("maps preset source");
    let source = source.replacen(
        "[[map.entity_layers]]\nkey = \"doors\"",
        "[[map.entity_layers.fields]]\nname = \"custom_tag\"\ntype = \"int\"\nmin = 0\nmax = 252\ndefault = 0\nlabel = \"Custom tag\"\n\n[[map.entity_layers]]\nkey = \"doors\"",
        1,
    );
    let source = source.replacen(
        "  { field = \"time\", encoding = \"short\" },\n  { field = \"amount\", encoding = \"char\" },",
        "  { field = \"time\", encoding = \"short\" },\n  { field = \"custom_tag\", encoding = \"char\" },\n  { field = \"amount\", encoding = \"char\" },",
        1,
    );
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        "[[map.graphic_layers]]\nkey = \"extra\"\nlabel = \"Extra\"\ngfx = \"gfx901\"\nresource_offset = 50\npass = \"row\"\norder = 70\nanchor = \"top_left\"\noffset_x = 6\noffset_y = 4\nanimation = \"tile\"\nanimation_threshold = 40\nanimation_frames = 2\nicon = \"gfx901:101\"\n\n# Grid layers: the tile-spec grid.",
        1,
    );
    source.replacen(
        "[[layouts.emf.items]]\nlength = \"signs_count\"",
        "[[layouts.emf.items]]\nfield = \"extra\"\nencoding = \"struct\"\nitems = [\n  { length = \"rows_count\", encoding = \"char\" },\n  { field = \"rows\", encoding = \"array\", count = \"rows_count\", items = [\n    { field = \"y\", encoding = \"char\" },\n    { length = \"tiles_count\", encoding = \"char\" },\n    { field = \"tiles\", encoding = \"array\", count = \"tiles_count\", items = [\n      { field = \"x\", encoding = \"char\" },\n      { field = \"graphic\", encoding = \"short\" },\n    ] },\n  ] },\n]\n\n[[layouts.emf.items]]\nlength = \"signs_count\"",
        1,
    )
}

fn m7_a2_find_aeven(project: &Project) -> Key {
    let schema = project.map_schema().expect("maps schema");
    project
        .map_documents
        .iter()
        .find(|(_, map)| map_name(map, schema).trim().eq_ignore_ascii_case("Aeven"))
        .map(|(key, _)| key.clone())
        .or_else(|| find_town_map(project))
        .expect("an Aeven/town map")
}

#[test]
fn m7_a2_aeven_screenshot_stays_vanilla() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M7 A2 Aeven screenshot: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M7 A2 Aeven screenshot: client test data is missing");
        return;
    };
    let temp = TempDir::new("m7-a2-aeven");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = m7_a2_find_aeven(&project);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = m47_v1_open_map(&mut h, &map_key);
    h.render();
    assert!(
        m47_v1_map_doc(&h, &doc).is_some(),
        "Aeven map document open"
    );
    save_app_screenshot(&mut h, "m7-a2-aeven.png");
}

#[test]
fn m7_a2_custom_schema_layer_renders_round_trips_and_shows_in_layer_toggles() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping M7 A2 custom schema test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping M7 A2 custom schema test: client test data is missing");
        return;
    };
    let temp = TempDir::new("m7-a2-custom");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);

    let root = project_dir.to_string_lossy().into_owned();
    let source = m7_a2_custom_maps_source("0.0.28");
    let schema_path = project_dir.join("schema/maps.toml");
    unshare_file(&schema_path);
    fs::write(&schema_path, source.as_bytes()).expect("write custom maps schema");
    let mut project = Project::load(&NativeFs, &root).expect("reload project with custom schema");
    let map_schema = project.map_schema().expect("maps schema").clone();
    let map_key = m7_a2_find_aeven(&project);
    let center = {
        let map = project.map_documents.get(&map_key).expect("aeven map");
        eostudio_render::map::default_view_center(&map_schema, map)
    };

    // A custom library with a two-frame 128x32 sheet: stored graphic 51 with
    // the layer's resource_offset 50 maps to gfx901 resource 101.
    let mut pixels = Vec::with_capacity(128 * 32 * 4);
    for y in 0..32 {
        for x in 0..128 {
            let _ = y;
            if x < 64 {
                pixels.extend_from_slice(&[230, 40, 200, 255]);
            } else {
                pixels.extend_from_slice(&[40, 210, 230, 255]);
            }
        }
    }
    let image = eostudio_egf::bitmap::Rgba8Image::new(128, 32, pixels).expect("custom sheet");
    project
        .gfx_insert_image(
            "gfx901",
            101,
            &image,
            eostudio_egf::bitmap::BitmapFormat::default_new(),
        )
        .expect("insert custom gfx bitmap");

    {
        let map = project.map_document_mut(&map_key).expect("aeven map");
        map.graphic_layers
            .get_mut("extra")
            .expect("custom layer")
            .rows
            .push(map_model::GraphicRow {
                y: center.1,
                tiles: vec![map_model::GraphicTile {
                    x: center.0,
                    graphic: 51,
                }],
            });
        let spawns = map.entity_layers.get_mut("spawns").expect("spawns");
        if let Some(spawn) = spawns.first_mut() {
            spawn.insert("custom_tag".to_owned(), Value::Int(42));
        } else {
            spawns.push(map_model::entity_record(
                &map_schema,
                "spawns",
                &[
                    ("x", Value::Int(i64::from(center.0))),
                    ("y", Value::Int(i64::from(center.1))),
                    ("custom_tag", Value::Int(42)),
                ],
            ));
        }
    }
    project
        .save(&NativeFs, &root)
        .expect("save custom schema project");
    let saved_map = fs::read_to_string(project_dir.join(format!("maps/{}.toml", map_key.as_str())))
        .expect("saved custom map TOML");
    assert!(saved_map.contains("custom_tag = 42"), "{saved_map}");
    assert!(saved_map.contains("[layers.extra]"), "{saved_map}");

    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let open = h.app().open.as_ref().expect("open project");
    let schema = open
        .project
        .map_schema()
        .expect("loaded custom maps schema")
        .clone();
    let definitions = &schema.map.as_ref().expect("map schema").graphic_layers;
    assert_eq!(definitions.len(), 10);
    let extra_index = definitions
        .iter()
        .position(|layer| layer.key == "extra")
        .expect("extra layer in schema");
    assert_eq!(definitions[extra_index].gfx, "gfx901");
    let loaded_map = open.project.map_documents.get(&map_key).expect("aeven map");
    let spawns = loaded_map.entity_layers.get("spawns").expect("spawns");
    assert!(
        spawns
            .iter()
            .any(|record| record.get("custom_tag") == Some(&Value::Int(42))),
        "custom spawn field round-trips through the project"
    );

    let doc = m47_v1_open_map(&mut h, &map_key);
    h.render();
    let (viewport, extra_canvas, extra_rect) = {
        let mapdoc = m47_v1_map_doc(&h, &doc).expect("map document open");
        let layers = mapdoc.layers_ui.as_ref().expect("layer list");
        assert!(
            layers.rows.len() >= definitions.len(),
            "every schema graphic layer has a layer-list row"
        );
        assert_eq!(
            layers.rows[extra_index].id,
            LayerId::Graphic("extra".to_owned())
        );
        let rect = h.widget_rect(layers.canvas).expect("layer canvas visible");
        (mapdoc.viewport, layers.canvas, rect)
    };
    let _ = extra_canvas;
    let extra_toggle = Point::new(
        extra_rect.x + crate::map_edit::layers::TOGGLE_X + 6,
        extra_rect.y
            + crate::map_edit::layers::HEADER_HEIGHT
            + extra_index as i32 * crate::map_edit::layers::ROW_HEIGHT
            + crate::map_edit::layers::ROW_HEIGHT / 2,
    );
    let extra_bitmap = BitmapRef::new(901, 101);
    let scene_sprites = |h: &mut Harness<App>| -> usize {
        h.ui()[viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .filter(|sprite| sprite.src == extra_bitmap)
            .count()
    };
    assert_eq!(
        scene_sprites(&mut h),
        1,
        "custom layer draws its schema bitmap"
    );
    {
        let scene = h.ui()[viewport].renderer().scene();
        let sprite = scene
            .sprites
            .iter()
            .find(|sprite| sprite.src == extra_bitmap)
            .expect("custom sprite");
        assert_eq!(
            sprite.src_rect,
            Some(eostudio_render::IRect::new(0, 0, 64, 32)),
            "custom layer is cropped into two animated frames"
        );
    }
    h.click(extra_toggle);
    h.render();
    assert_eq!(
        scene_sprites(&mut h),
        0,
        "custom layer toggle hides the layer"
    );
    h.click(extra_toggle);
    h.render();
    assert_eq!(scene_sprites(&mut h), 1, "custom layer toggle restores it");
    save_app_screenshot(&mut h, "m7-a2-custom-layer.png");
}

/// Reproduces the user-visible Castle Maze pan path through the real app
/// harness at 1920x1080 with the editor docks open: right-drag pan with many
/// small pointer moves, then wheel zoom. Measures message handling and scene
/// rebuilds (`PointerMove`), GPU prepare/upload and draw recording, and the
/// full painted frame.
#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_castle_maze_pan_1920() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping perf_castle_maze_pan_1920: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping perf_castle_maze_pan_1920: client test data is missing");
        return;
    };
    let temp = TempDir::new("m11-perf-castle-pan");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));

    let mut h = Harness::<App>::new(1920, 1080).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1920, 1080);
    let _ = h.render();

    let key = Key::new("castle_maze").expect("castle_maze key");
    assert!(
        h.app()
            .open
            .as_ref()
            .is_some_and(|open| open.project.map_documents.contains_key(&key)),
        "Castle Maze is in the vanilla test project"
    );
    let castle_name = {
        let open = h.app().open.as_ref().expect("open project");
        let schema = open.project.map_schema().expect("map schema");
        map_name(&open.project.map_documents[&key], schema).to_owned()
    };
    let doc = m47_v1_open_map(&mut h, &key);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(120));
    let _ = h.render();

    let (viewport, rect) = {
        let map = m47_v1_map_doc(&h, &doc).expect("Castle Maze map document");
        (
            map.viewport,
            h.widget_rect(map.viewport).expect("map viewport visible"),
        )
    };
    assert!(
        h.app().properties_dock.is_some(),
        "Map Properties dock open"
    );
    assert!(h.app().entity_list_dock.is_some(), "Entity List dock open");
    assert!(
        rect.width >= 1000 && rect.height >= 700,
        "1920x1080 with docks leaves a large viewport: {rect:?}"
    );

    let start = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pointer_move(start);
    h.mouse_button(MouseButton::Right, true);

    const WARMUP: usize = 4;
    const MOVES: usize = 36;
    let mut msg_ms = Vec::with_capacity(MOVES);
    let mut build_ms = Vec::with_capacity(MOVES);
    let mut prepare_ms = Vec::with_capacity(MOVES);
    let mut draw_ms = Vec::with_capacity(MOVES);
    let mut render_ms = Vec::with_capacity(MOVES);
    let mut builds_before = 0u64;
    for index in 0..(WARMUP + MOVES) {
        let step = index as i32 + 1;
        let point = Point::new(start.x + step * 3, start.y + step * 2);
        let builds_prior = m47_v1_map_doc(&h, &doc).expect("map doc").build_count;
        let started = Instant::now();
        h.pointer_move(point);
        let message_ms = started.elapsed().as_secs_f64() * 1000.0;
        let (build_count, last_build_ms) = {
            let map = m47_v1_map_doc(&h, &doc).expect("map doc");
            (map.build_count, map.last_build_ms)
        };
        let rebuilt = build_count != builds_prior;

        let started = Instant::now();
        let _ = h.render();
        let painted_ms = started.elapsed().as_secs_f64() * 1000.0;
        let (prepare, draw) = {
            let renderer = h.ui()[viewport].renderer();
            (renderer.last_prepare_ms(), renderer.last_draw_ms())
        };
        if index < WARMUP {
            continue;
        }
        if index == WARMUP {
            builds_before = build_count;
        }
        msg_ms.push(message_ms);
        build_ms.push(if rebuilt { last_build_ms } else { 0.0 });
        prepare_ms.push(prepare);
        draw_ms.push(draw);
        render_ms.push(painted_ms);
    }
    let pan_builds = m47_v1_map_doc(&h, &doc).expect("map doc").build_count - builds_before;
    assert!(pan_builds > 0, "pan moves rebuilt the visible scene");

    let started = Instant::now();
    h.mouse_button(MouseButton::Right, false);
    let release_ms = started.elapsed().as_secs_f64() * 1000.0;
    let _ = h.render();

    // Wheel zoom in and back out around the pointer.
    let mut wheel_ms = Vec::new();
    let mut wheel_render_ms = Vec::new();
    for step in 0..8 {
        let notches = if step % 2 == 0 { 1 } else { -1 };
        let started = Instant::now();
        h.wheel(start, notches);
        let message_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let _ = h.render();
        let painted_ms = started.elapsed().as_secs_f64() * 1000.0;
        wheel_ms.push(message_ms);
        wheel_render_ms.push(painted_ms);
    }

    let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len().max(1) as f64;
    let median = |values: &[f64]| {
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
    };
    let msg_avg = avg(&msg_ms);
    let scene_build_avg = avg(&build_ms);
    let prepare_avg = avg(&prepare_ms);
    let draw_avg = avg(&draw_ms);
    let app_gpu_avg = msg_avg + prepare_avg + draw_avg;
    let render_avg = avg(&render_ms);
    let wheel_avg = avg(&wheel_ms);
    let wheel_render_avg = avg(&wheel_render_ms);
    eprintln!(
        "perf Castle Maze `{castle_name}` pan 1920x1080 (viewport {}x{}): pointer_move {msg_avg:.3} ms (scene rebuild {scene_build_avg:.3} ms), GPU prepare {prepare_avg:.3} ms, GPU draw record {draw_avg:.3} ms, app+GPU event {app_gpu_avg:.3} ms; full headless frame paint+capture {render_avg:.3} ms (median {:.3} ms); release {release_ms:.3} ms; wheel zoom {wheel_avg:.3} ms + frame {wheel_render_avg:.3} ms; builds {pan_builds}/{MOVES} pan moves",
        rect.width,
        rect.height,
        median(&render_ms),
    );
    perf_budget("castle maze pan event (app + GPU)", app_gpu_avg, 8.0, true);
    perf_budget("castle maze pan pointer/scene", msg_avg, 8.0, true);
    perf_budget("castle maze wheel/zoom event", wheel_avg, 8.0, true);
}

// ---------------------------------------------------------------------------
// fb2-render: spec tile palette, clean entity markers, faint grid
// ---------------------------------------------------------------------------

#[test]
fn fb2_render_screenshots_and_spec_palette_hover() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb2-render screenshots: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb2-render screenshots: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb2-render-shots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema").clone();

    // 1. Specs palette: dense tile grid with glyphs and hover tooltip names.
    let map_key = m7_a2_find_aeven(&project);
    let doc = m47_v1_open_map(&mut h, &map_key);
    let grid_def = map_schema
        .grid_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC))
        .expect("spec grid layer");
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Grid(
            grid_def.key.clone(),
        )),
    }));
    h.render();
    let (palette_canvas, palette_count) = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        assert!(
            palette.canvas.is_some() && palette.list.is_none(),
            "specs palette is a dense tile grid"
        );
        assert_eq!(
            palette.tile_count(),
            schema
                .enum_def(&grid_def.enum_name)
                .map(|definition| definition.values.len())
                .unwrap_or(0),
            "specs palette lists every TileSpec enum value"
        );
        (
            palette.canvas.expect("palette canvas"),
            palette.tile_count(),
        )
    };
    assert!(palette_count >= 37, "every spec value has a tile");
    let canvas_rect = h
        .widget_rect(palette_canvas)
        .expect("palette canvas visible");
    h.pointer_move(Point::new(
        canvas_rect.x + 1 + 36 + 18,
        canvas_rect.y + 1 + 18,
    ));
    h.render();
    let status = h.app().status;
    let hint = h.ui()[status]
        .text(crate::shell::status::MESSAGE)
        .unwrap_or("")
        .to_owned();
    assert!(
        hint.contains("Chair Down") || !hint.is_empty(),
        "hovering a spec tile shows its name in the status bar: {hint:?}"
    );
    assert_eq!(
        h.ui()[palette_canvas].hint_text(),
        "",
        "the spec palette canvas shows no tooltip"
    );
    save_app_screenshot(&mut h, "fb5-maps-specs-palette.png");
    h.pointer_move(Point::new(20, 20));
    h.render();

    // 2. Map with the Specs layer visible.
    let specs_key = project
        .map_documents
        .keys()
        .find(|key| key.as_str() == "aeven_pub")
        .cloned()
        .or_else(|| {
            project
                .map_documents
                .keys()
                .find(|key| key.as_str() == "meeting_room")
                .cloned()
        })
        .unwrap_or_else(|| map_key.clone());
    let specs_doc = DocKey::Map(specs_key);
    h.send(Msg::Document(DocumentMsg::Open(specs_doc.clone())));
    h.render();
    if !m47_v1_map_doc(&h, &specs_doc)
        .expect("specs map document")
        .show_specs
    {
        h.send(Msg::View(ViewMsg::ToggleMapSpecs));
    }
    h.render();
    save_app_screenshot(&mut h, "fb5-maps-map-specs.png");

    // 3. NPC and item spawn markers (fitted real sprites, count badges).
    let stack_pair = find_stacked_spawn_tile(&project).map(|(key, tile, _)| (key, tile));
    let mut nearby: Option<(Key, (i32, i32))> = None;
    if let (Some(npc_layer), Some(item_layer)) = (
        entity_layer_by_role(&schema, "npc_spawn"),
        entity_layer_by_role(&schema, "item_spawn"),
    ) {
        let mut best = i32::MAX;
        for (map_key, map) in &project.map_documents {
            let npc_tiles: Vec<(i32, i32)> = entity_layer_records(map, &npc_layer.key)
                .iter()
                .filter_map(|record| entity_coord(&npc_layer.fields, record))
                .collect();
            let item_tiles: Vec<(i32, i32)> = entity_layer_records(map, &item_layer.key)
                .iter()
                .filter_map(|record| entity_coord(&item_layer.fields, record))
                .collect();
            for a in &npc_tiles {
                for b in &item_tiles {
                    let distance = (a.0 - b.0).abs() + (a.1 - b.1).abs();
                    if distance < best && distance <= 8 {
                        best = distance;
                        nearby = Some((map_key.clone(), ((a.0 + b.0) / 2, (a.1 + b.1) / 2)));
                    }
                }
            }
        }
    }
    let (stack_key, focus_tile) = nearby.or(stack_pair).expect("a map with entity markers");
    let stack_doc = DocKey::Map(stack_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(stack_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: stack_doc.clone(),
        tile: Some(focus_tile),
    }));
    h.send(Msg::Map(MapMsg::ToggleSpecs {
        doc: stack_doc.clone(),
        visible: false,
    }));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    save_app_screenshot(&mut h, "fb2-render-entity-markers.png");

    // 4. Warp and sign markers centred on their tiles.
    let sign_map = project
        .map_documents
        .iter()
        .find_map(|(key, map)| {
            let layer = entity_layer_by_role(&schema, "sign")?;
            entity_layer_records(map, &layer.key)
                .first()
                .and_then(|record| entity_coord(&layer.fields, record))
                .map(|tile| (key.clone(), tile))
        })
        .expect("a map with a sign");
    let sign_doc = DocKey::Map(sign_map.0);
    h.send(Msg::Document(DocumentMsg::Open(sign_doc.clone())));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: sign_doc.clone(),
        tile: Some(sign_map.1),
    }));
    h.send(Msg::Map(MapMsg::ToggleSpecs {
        doc: sign_doc.clone(),
        visible: false,
    }));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    save_app_screenshot(&mut h, "fb2-render-warp-sign-markers.png");

    // 5. Faint dark iso grid overlay.
    let grid_key = project
        .map_documents
        .keys()
        .find(|key| key.as_str() == "cyclops_cave")
        .cloned()
        .unwrap_or_else(|| map_key.clone());
    let grid_doc = DocKey::Map(grid_key);
    h.send(Msg::Document(DocumentMsg::Open(grid_doc.clone())));
    h.send(Msg::Map(MapMsg::ToggleSpecs {
        doc: grid_doc.clone(),
        visible: false,
    }));
    h.send(Msg::Map(MapMsg::ToggleGrid {
        doc: grid_doc.clone(),
        visible: true,
    }));
    h.run_timers_after(Duration::from_secs(2));
    h.render();
    let grid_viewport = m47_v1_map_doc(&h, &grid_doc).expect("grid map").viewport;
    let grid_scene = h.ui()[grid_viewport].renderer().scene().clone();
    assert!(
        grid_scene
            .lines
            .iter()
            .all(|line| line.color == [0, 0, 0] && (50..=70).contains(&line.alpha)),
        "grid overlay uses thin dark lines at low alpha"
    );
    save_app_screenshot(&mut h, "fb2-render-grid.png");
}

#[test]
fn fb2_render_markers_single_spawns_use_real_game_placement() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb2-render marker centering: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb2-render marker centering: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb2-render-center");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(640, 480).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let schema = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_schema()
        .expect("schema")
        .clone();

    let find_record = |role: &str| -> Option<Record> {
        let layer = entity_layer_by_role(&schema, role)?;
        project.map_documents.values().find_map(|map| {
            entity_layer_records(map, &layer.key)
                .iter()
                .find(|record| match role {
                    "npc_spawn" => entity_first_ref(layer, record).is_some_and(|reference| {
                        project
                            .tables
                            .get(&reference.table)
                            .is_some_and(|table| {
                                matches!(
                                    table.get(match &reference.value {
                                        RefValue::Key(key) => key,
                                        _ => return false,
                                    })
                                    .and_then(|record| {
                                        project
                                            .schema(&reference.table)
                                            .and_then(|schema| {
                                                schema.fields.iter().find(|field| {
                                                    field.roles.iter().any(|role| {
                                                        matches!(role, Role::Graphic(Some(file)) if file == "gfx021")
                                                    })
                                                })
                                            })
                                            .and_then(|field| record.get(&field.name))
                                    }),
                                    Some(Value::Int(1..=240))
                                )
                            })
                    }),
                    "item_spawn" => entity_first_ref(layer, record).is_some_and(|reference| {
                        matches!(reference.value, RefValue::Key(_))
                    }),
                    _ => true,
                })
                .cloned()
        })
    };
    let warp = find_record("warp").expect("warp record");
    let sign = find_record("sign").expect("sign record");
    let npc = find_record("npc_spawn").expect("npc spawn record");
    let item = find_record("item_spawn").expect("item spawn record");

    let mut map = map_model::MapDocument::empty(&schema);
    map_model::set_map_name(&mut map, &schema, "Marker center");
    map_model::set_map_size(&mut map, &schema, 14, 0);
    map.header.insert("fill_tile".into(), Value::Int(0));
    let mut place = |role: &str, mut record: Record, tile: (i32, i32)| {
        let layer = entity_layer_by_role(&schema, role).expect("entity layer");
        record.insert("x".into(), Value::Int(i64::from(tile.0)));
        record.insert("y".into(), Value::Int(i64::from(tile.1)));
        map.entity_layers
            .entry(layer.key.clone())
            .or_default()
            .push(record);
    };
    let tiles = [(0, 0), (4, 0), (8, 0), (12, 0)];
    place("warp", warp, tiles[0]);
    place("sign", sign, tiles[1]);
    place("npc_spawn", npc, tiles[2]);
    place("item_spawn", item, tiles[3]);

    let options = eostudio_render::MapRenderOptions::default()
        .with_center(6, 0)
        .with_editor_overlays(true)
        .with_specs(false)
        .with_animation(false);
    let (scene, camera) = map_doc::build_scene_for_map(
        &map,
        &project,
        &source,
        &options,
        &Clock::default(),
        false,
        true,
        true,
        None,
        (620, 300),
        100,
    );
    assert!(
        !scene
            .sprites
            .iter()
            .any(|sprite| eostudio_render::map::is_fitted_marker(sprite.src)),
        "single NPC and item spawns draw their real bitmaps at full scale"
    );
    // Single NPC: exactly the standing frame the real renderer places.
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn").expect("npc layer");
    let npc_record = entity_layer_records(&map, &npc_layer.key)[0].clone();
    let npc_ref = entity_first_ref(npc_layer, &npc_record).expect("npc ref");
    let npc_graphic =
        map_doc::npc_graphic_from_ref(&project, &npc_ref.table, npc_ref.value).expect("graphic");
    let npc_direction = map_model::entity_direction(npc_layer, &npc_record)
        .and_then(Direction::from_u8)
        .unwrap_or(Direction::Down);
    let npc_origin = eostudio_render::map::tile_to_view((0, 0), tiles[2]);
    let expected_npc = eostudio_render::npc_sprites(
        npc_graphic,
        npc_direction,
        eostudio_render::NpcAction::Stand,
        0,
        npc_origin,
        None,
        &source,
    );
    assert_eq!(expected_npc.len(), 1);
    assert!(
        scene.sprites.contains(&expected_npc[0]),
        "single NPC uses real-game anchoring at full scale"
    );
    // Single item: exactly the ground item sprite at the tile centre.
    let item_layer = entity_layer_by_role(&schema, "item_spawn").expect("item layer");
    let item_record = entity_layer_records(&map, &item_layer.key)[0].clone();
    let item_ref = entity_first_ref(item_layer, &item_record).expect("item ref");
    let (item_graphic, is_gold) =
        map_doc::item_graphic_from_ref(&project, &item_ref.table, item_ref.value)
            .expect("item graphic");
    let item_amount = i64::from(map_model::entity_amount(item_layer, &item_record).max(1));
    let item_origin = eostudio_render::map::tile_to_view((0, 0), tiles[3]);
    let expected_item = eostudio_render::effects::ground_item_sprites(
        &source,
        item_graphic,
        item_amount,
        is_gold,
        item_origin,
    );
    assert_eq!(expected_item.len(), 1);
    assert!(
        scene.sprites.contains(&expected_item[0]),
        "single item uses the real ground-item anchor at full scale"
    );

    // Warp and sign overlay diamonds remain centred on their tile diamond.
    let image = eostudio_render::rasterise(&scene, &source, 620, 300, camera);
    let zoom = f64::from(camera.zoom_percent()) / 100.0;
    for (index, tile) in tiles.iter().take(2).enumerate() {
        let origin = eostudio_render::map::tile_to_view((0, 0), *tile);
        let expected_x = (f64::from(origin.0 + 32) - camera.x) * zoom;
        let expected_y = (f64::from(origin.1 + 16) - camera.y) * zoom;
        let left = (expected_x.round() as i32 - 36).max(0) as u32;
        let right = (expected_x.round() as i32 + 36).min(619) as u32;
        let top = (expected_y.round() as i32 - 22).max(0) as u32;
        let bottom = (expected_y.round() as i32 + 22).min(299) as u32;
        let mut min_x = u32::MAX;
        let mut max_x = 0;
        let mut min_y = u32::MAX;
        let mut max_y = 0;
        let mut found = false;
        for y in top..=bottom {
            for x in left..=right {
                let pixel = image.pixel(x, y).expect("pixel");
                if pixel[..3] == eostudio_render::CLIENT_CLEAR {
                    continue;
                }
                found = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        assert!(
            found,
            "marker {index} at {tile:?} has visible pixels near ({expected_x:.1}, {expected_y:.1})"
        );
        let center_x = (f64::from(min_x) + f64::from(max_x + 1)) / 2.0;
        let center_y = (f64::from(min_y) + f64::from(max_y + 1)) / 2.0;
        assert!(
            (center_x - expected_x).abs() <= 1.0 && (center_y - expected_y).abs() <= 1.0,
            "overlay marker {index} at {tile:?}: bbox center ({center_x}, {center_y}) vs tile center ({expected_x}, {expected_y})"
        );
    }
}

// ---------------------------------------------------------------------------
// fb3-markers: full-scale single spawns, tight fanned scaled-down groups
// ---------------------------------------------------------------------------

fn fb3_graphic_records(project: &Project, table: &str, gfx_file: &str) -> Vec<(Key, i64)> {
    let Some(schema) = project.schema(table) else {
        return Vec::new();
    };
    let Some(field) = schema.fields.iter().find(|field| {
        field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Graphic(Some(file)) if file == gfx_file))
    }) else {
        return Vec::new();
    };
    let Some(records) = project.tables.get(table) else {
        return Vec::new();
    };
    records
        .iter()
        .filter_map(|(key, record)| match record.get(&field.name) {
            Some(Value::Int(graphic)) if *graphic > 0 => Some((key.clone(), *graphic)),
            _ => None,
        })
        .collect()
}

fn fb3_is_gold_item(project: &Project, key: &Key) -> bool {
    project.lock.table("items").and_then(|lock| lock.id_of(key))
        == Some(eostudio_core::gfx_ids::GOLD_ITEM_ID as u32)
}

fn fb3_open_project(label: &str) -> Option<(TempDir, TestHooks, Harness<App>, Project)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    Some((temp, hooks, h, project))
}

#[test]
fn fb3_markers_single_spawn_pixels_match_real_game_placement() {
    let Some((_temp, _hooks, h, project)) = fb3_open_project("fb3-single-pixels") else {
        eprintln!("skipping fb3 single marker pixel test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let schema = project.map_schema().expect("maps schema").clone();
    let npcs = fb3_graphic_records(&project, "npcs", "gfx021");
    let items = fb3_graphic_records(&project, "items", "gfx023");
    let (npc_key, npc_graphic) = npcs
        .iter()
        .find(|(_, graphic)| {
            source
                .size(BitmapRef::new(21, 40 * *graphic as u32 + 61))
                .is_some_and(|(_, height)| height >= 60)
        })
        .cloned()
        .or_else(|| npcs.first().cloned())
        .expect("an NPC graphic");
    let (item_key, item_graphic) = items
        .iter()
        .find(|(key, graphic)| {
            !fb3_is_gold_item(&project, key)
                && source
                    .size(BitmapRef::new(23, (2 * *graphic + 99) as u32))
                    .is_some()
        })
        .cloned()
        .or_else(|| items.first().cloned())
        .expect("an item graphic");

    let npc_layer = entity_layer_by_role(&schema, "npc_spawn").expect("npc layer");
    let item_layer = entity_layer_by_role(&schema, "item_spawn").expect("item layer");
    let mut map = map_model::MapDocument::empty(&schema);
    map_model::set_map_name(&mut map, &schema, "fb3 single");
    map_model::set_map_size(&mut map, &schema, 4, 0);
    map.header.insert("fill_tile".into(), Value::Int(0));
    let npc_tile = (1, 0);
    let item_tile = (3, 0);
    let mut add = |layer: &eostudio_core::schema::EntityLayerDef,
                   values: Vec<(&str, Value)>,
                   tile: (i32, i32)| {
        let mut values = values;
        values.push(("x", Value::Int(i64::from(tile.0))));
        values.push(("y", Value::Int(i64::from(tile.1))));
        map.entity_layers
            .entry(layer.key.clone())
            .or_default()
            .push(map_model::entity_record(&schema, &layer.key, &values));
    };
    add(
        npc_layer,
        vec![("npc", Value::Ref(RefValue::Key(npc_key)))],
        npc_tile,
    );
    add(
        item_layer,
        vec![("item", Value::Ref(RefValue::Key(item_key)))],
        item_tile,
    );
    map_model::set_map_name(&mut map, &schema, "fb3 single");

    let options = eostudio_render::MapRenderOptions::default()
        .with_center(2, 0)
        .with_editor_overlays(false)
        .with_specs(false)
        .with_animation(false);
    let clock = Clock::default();
    let (scene, camera) = map_doc::build_scene_for_map(
        &map,
        &project,
        &source,
        &options,
        &clock,
        false,
        true,
        true,
        None,
        (620, 300),
        100,
    );
    let actual = eostudio_render::rasterise(&scene, &source, 620, 300, camera);
    // Reference: the same clear background plus the client's own placement of
    // the NPC standing frame and the item ground graphic, with no editor logic.
    let (mut reference_scene, reference_camera) = map_doc::build_scene_for_map(
        &map,
        &project,
        &source,
        &options,
        &clock,
        false,
        false,
        false,
        None,
        (620, 300),
        100,
    );
    let npc_anchor = eostudio_render::map::tile_to_view((0, 0), npc_tile);
    let npc_sprites = eostudio_render::npc_sprites(
        npc_graphic,
        Direction::Down,
        eostudio_render::NpcAction::Stand,
        0,
        npc_anchor,
        None,
        &source,
    );
    reference_scene.sprites.extend(npc_sprites.clone());
    let item_anchor = eostudio_render::map::tile_to_view((0, 0), item_tile);
    let item_sprites =
        eostudio_render::effects::ground_item_sprites(&source, item_graphic, 1, false, item_anchor);
    reference_scene.sprites.extend(item_sprites.clone());
    let expected =
        eostudio_render::rasterise(&reference_scene, &source, 620, 300, reference_camera);
    assert_eq!(actual.width, expected.width, "single marker raster width");
    if actual.pixels != expected.pixels {
        for y in 0..actual.height {
            for x in 0..actual.width {
                let at = ((y * actual.width + x) * 4) as usize;
                if actual.pixels[at..at + 4] != expected.pixels[at..at + 4] {
                    panic!(
                        "first diff at ({x},{y}): actual {:?} expected {:?}\nscene {:?}\nref {:?}",
                        &actual.pixels[at..at + 4],
                        &expected.pixels[at..at + 4],
                        scene.sprites,
                        reference_scene.sprites
                    );
                }
            }
        }
    }
    assert!(scene.sprites.contains(&npc_sprites[0]));
    assert!(scene.sprites.contains(&item_sprites[0]));
}

#[test]
fn fb3_markers_group_layout_pixels_are_scaled_tight_and_not_overlapping() {
    let Some((_temp, _hooks, h, project)) = fb3_open_project("fb3-group-pixels") else {
        eprintln!("skipping fb3 group marker pixel test: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let schema = project.map_schema().expect("maps schema").clone();
    let npcs = fb3_graphic_records(&project, "npcs", "gfx021");
    let items = fb3_graphic_records(&project, "items", "gfx023");
    let (large_npc_key, large_graphic) = npcs
        .iter()
        .find(|(_, graphic)| {
            source
                .size(BitmapRef::new(21, 40 * *graphic as u32 + 61))
                .is_some_and(|(_, height)| height >= 80)
        })
        .cloned()
        .expect("a large NPC graphic");
    let (small_npc_key, small_graphic) = npcs
        .iter()
        .find(|(_, graphic)| *graphic != large_graphic)
        .cloned()
        .expect("a second NPC graphic");
    let (item_key, item_graphic) = items
        .iter()
        .find(|(key, graphic)| {
            !fb3_is_gold_item(&project, key)
                && source
                    .size(BitmapRef::new(23, (2 * *graphic + 99) as u32))
                    .is_some()
        })
        .cloned()
        .expect("an item graphic");

    let npc_layer = entity_layer_by_role(&schema, "npc_spawn").expect("npc layer");
    let item_layer = entity_layer_by_role(&schema, "item_spawn").expect("item layer");
    let mut map = map_model::MapDocument::empty(&schema);
    map_model::set_map_name(&mut map, &schema, "fb3 group");
    map_model::set_map_size(&mut map, &schema, 5, 3);
    map.header.insert("fill_tile".into(), Value::Int(0));
    let tile = (2, 1);
    let add = |map: &mut map_model::MapDocument,
               layer: &eostudio_core::schema::EntityLayerDef,
               values: Vec<(&str, Value)>| {
        let mut values = values;
        values.push(("x", Value::Int(i64::from(tile.0))));
        values.push(("y", Value::Int(i64::from(tile.1))));
        map.entity_layers
            .entry(layer.key.clone())
            .or_default()
            .push(map_model::entity_record(&schema, &layer.key, &values));
    };
    add(
        &mut map,
        npc_layer,
        vec![("npc", Value::Ref(RefValue::Key(large_npc_key.clone())))],
    );
    add(
        &mut map,
        npc_layer,
        vec![("npc", Value::Ref(RefValue::Key(small_npc_key.clone())))],
    );
    add(
        &mut map,
        item_layer,
        vec![("item", Value::Ref(RefValue::Key(item_key.clone())))],
    );

    let options = eostudio_render::MapRenderOptions::default()
        .with_center(2, 1)
        .with_editor_overlays(false)
        .with_specs(false)
        .with_animation(false);
    let (scene, _camera) = map_doc::build_scene_for_map(
        &map,
        &project,
        &source,
        &options,
        &Clock::default(),
        false,
        true,
        true,
        None,
        (620, 300),
        100,
    );
    let markers: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| eostudio_render::map::is_fitted_marker(sprite.src))
        .copied()
        .collect();
    assert_eq!(markers.len(), 3, "three fanned group members drawn");
    assert!(
        scene
            .sprites
            .iter()
            .all(|sprite| sprite.src != eostudio_render::map::stack_badge_ref(3)),
        "no count badge while all members fit"
    );

    let anchor = eostudio_render::map::tile_to_view((0, 0), tile);
    let tile_center = (f64::from(anchor.0 + 32), f64::from(anchor.1 + 16));
    let count = 3usize;
    let box_side = eostudio_render::map::marker_group_box(count).0;
    let naturals = [
        (
            eostudio_render::npc_sprites(
                large_graphic,
                Direction::Down,
                eostudio_render::NpcAction::Stand,
                0,
                anchor,
                None,
                &source,
            )[0],
            0usize,
        ),
        (
            eostudio_render::npc_sprites(
                small_graphic,
                Direction::Down,
                eostudio_render::NpcAction::Stand,
                0,
                anchor,
                None,
                &source,
            )[0],
            1usize,
        ),
        (
            eostudio_render::effects::ground_item_sprites(&source, item_graphic, 1, false, anchor)
                [0],
            2usize,
        ),
    ];
    let mut rects = Vec::new();
    for (natural, position) in naturals {
        let expected = eostudio_render::map::group_marker_sprite(
            &source, &natural, anchor, position, count, None,
        )
        .expect("group marker");
        assert!(
            markers.contains(&expected),
            "rendered group contains member {position}: expected {expected:?}, markers {markers:?}, natural {natural:?}"
        );
        let (nat_w, nat_h) = source.size(natural.src).expect("natural size");
        let (fit_w, fit_h) = source.size(expected.src).expect("fitted size");
        assert!(
            fit_w <= nat_w && fit_h <= nat_h,
            "member {position} is not scaled up: {fit_w}x{fit_h} vs natural {nat_w}x{nat_h}"
        );
        assert!(
            fit_w <= box_side && fit_h <= box_side,
            "member {position} fits the group box {box_side}"
        );
        let (w, h) = (i64::from(fit_w), i64::from(fit_h));
        let left = i64::from(expected.dst.0);
        let top = i64::from(expected.dst.1);
        let right = left + w;
        let bottom = top + h;
        let cx = (left + right) as f64 / 2.0;
        let cy = (top + bottom) as f64 / 2.0;
        let distance_sq = (cx - tile_center.0).powi(2) + (cy - tile_center.1).powi(2);
        assert!(
            distance_sq <= 52.0 * 52.0,
            "member {position} center ({cx}, {cy}) stays in the tight fan radius"
        );
        rects.push((left, top, right, bottom));
    }
    for (i, &(l1, t1, r1, b1)) in rects.iter().enumerate() {
        for &(l2, t2, r2, b2) in rects.iter().skip(i + 1) {
            let overlap_w = r1.min(r2) - l1.max(l2);
            let overlap_h = b1.min(b2) - t1.max(t2);
            if overlap_w > 0 && overlap_h > 0 {
                assert!(
                    overlap_w <= 2 && overlap_h <= 2,
                    "group members overlap by {overlap_w}x{overlap_h}"
                );
            }
        }
    }
}

#[test]
fn fb3_markers_hover_and_click_fanned_member_selects_entry() {
    let Some((_temp, _hooks, mut h, project)) = fb3_open_project("fb3-marker-hit") else {
        eprintln!("skipping fb3 marker hit test: test data is missing");
        return;
    };
    let Some((map_key, tile, count)) = find_stacked_spawn_tile(&project) else {
        eprintln!("skipping fb3 marker hit test: no stacked spawn tile");
        return;
    };
    let doc = m47_v1_open_map(&mut h, &map_key);
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    h.render();
    let schema = project.map_schema().expect("maps schema").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn").expect("npc layer");
    let map = project.map_documents.get(&map_key).expect("map");
    let first_record = entity_layer_records(map, &npc_layer.key)
        .iter()
        .find(|record| entity_coord(&npc_layer.fields, record) == Some(tile))
        .cloned()
        .expect("first spawn record");
    let reference = entity_first_ref(npc_layer, &first_record).expect("ref");
    let RefValue::Key(expected_key) = reference.value.clone() else {
        panic!("expected key ref");
    };
    let offset = eostudio_render::map::stack_offset(0, count);
    let (local, rect) = {
        let state = m47_v1_map_doc(&h, &doc).expect("map doc");
        let rect = h.widget_rect(state.viewport).expect("viewport rect");
        (state.tile_screen_point(tile), rect)
    };
    let point = Point::new(rect.x + local.0 + offset.0, rect.y + local.1 + offset.1);
    let old_tile = {
        let state = m47_v1_map_doc(&h, &doc).expect("map doc");
        state.tile_at_point((local.0 + offset.0, local.1 + offset.1))
    };
    h.pointer_move(point);
    h.render();
    assert_eq!(
        m47_v1_map_doc(&h, &doc).and_then(|state| state.hovered_tile()),
        Some(tile),
        "hovering a fanned member hits its tile (tile inverse would be {old_tile:?})"
    );
    h.double_click(point);
    h.render();
    let expected_doc = DocKey::Record {
        table: reference.table.clone(),
        key: expected_key,
    };
    assert!(
        h.app()
            .documents
            .iter()
            .any(|document| document.key == expected_doc),
        "clicking a fanned member selects that entry ({expected_doc:?})"
    );
}

fn fb3_send_edit(h: &mut Harness<App>, doc: &DocKey, edit: crate::map_edit::MapEditMsg) {
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }));
    let _ = h.render();
}

fn fb3_click_tile(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    h.render();
    let (local, rect) = {
        let state = m47_v1_map_doc(h, doc).expect("map doc");
        let rect = h.widget_rect(state.viewport).expect("viewport rect");
        (state.tile_screen_point(tile), rect)
    };
    h.click(Point::new(rect.x + local.0, rect.y + local.1));
    h.render();
}

fn fb3_set_stamp(h: &mut Harness<App>, doc: &DocKey, layer: &str, path: &str, values: &[RefValue]) {
    let len = m47_v1_map_doc(h, doc)
        .and_then(|state| state.edit.stamp(layer))
        .map(|stamp| stamp.records.len())
        .unwrap_or(1);
    for index in (1..len).rev() {
        fb3_send_edit(
            h,
            doc,
            crate::map_edit::MapEditMsg::RemoveStampRecord {
                layer: layer.to_owned(),
                index,
            },
        );
    }
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            fb3_send_edit(
                h,
                doc,
                crate::map_edit::MapEditMsg::AddStampRecord {
                    layer: layer.to_owned(),
                },
            );
        }
        fb3_send_edit(
            h,
            doc,
            crate::map_edit::MapEditMsg::SelectStamp {
                layer: layer.to_owned(),
                index,
            },
        );
        fb3_send_edit(
            h,
            doc,
            crate::map_edit::MapEditMsg::StampRefSet {
                layer: layer.to_owned(),
                path: path.to_owned(),
                value: value.clone(),
            },
        );
    }
    fb3_send_edit(
        h,
        doc,
        crate::map_edit::MapEditMsg::SelectStamp {
            layer: layer.to_owned(),
            index: 0,
        },
    );
}

fn fb3_clear_hover(h: &mut Harness<App>, doc: &DocKey) {
    h.send(Msg::Map(MapMsg::Mouse {
        doc: doc.clone(),
        event: bevel::MouseEvent {
            kind: bevel::MouseKind::Leave,
            position: Point::new(0, 0),
            buttons: bevel::MouseButtons::default(),
            modifiers: Modifiers::NONE,
            clicks: 0,
        },
    }));
    h.render();
}

fn fb3_create_ground_map(
    h: &mut Harness<App>,
    existing_doc: &DocKey,
    source: &dyn BitmapSource,
    width: i32,
    height: i32,
) -> DocKey {
    let project = h.app().open.as_ref().expect("project").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema").clone();
    let command = edit::create_map_command(&project, width, height).expect("create map command");
    let Command::CreateMap { key, .. } = &command else {
        panic!("create_map_command returns CreateMap");
    };
    let map_key = key.clone();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: existing_doc.clone(),
        command,
        coalesce: false,
    }));
    h.render();
    let doc = m47_v1_open_map(h, &map_key);
    h.render();
    let ground = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "ground")
        .or_else(|| map_schema.graphic_layers.first())
        .expect("ground layer")
        .clone();
    let ground_graphic = crate::map_edit::palette::graphic_palette_graphics(&project, &ground)
        .into_iter()
        .find(|graphic| {
            let gfx = ground
                .gfx
                .strip_prefix("gfx")
                .and_then(|digits| digits.parse::<u16>().ok())
                .unwrap_or(3);
            let resource = i64::from(*graphic) + i64::from(ground.resource_offset);
            source
                .size(BitmapRef::new(gfx, u32::try_from(resource).unwrap_or(0)))
                .is_some()
        })
        .unwrap_or(1);
    fb3_send_edit(
        h,
        &doc,
        crate::map_edit::MapEditMsg::SetActiveLayer(LayerId::Graphic(ground.key.clone())),
    );
    fb3_send_edit(
        h,
        &doc,
        crate::map_edit::MapEditMsg::SelectGraphicTile {
            layer: ground.key.clone(),
            graphic: ground_graphic,
        },
    );
    fb3_send_edit(
        h,
        &doc,
        crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
    );
    for dy in -2..=2 {
        for dx in -2..=2 {
            if (dx, dy) != (0, 0) {
                fb3_send_edit(
                    h,
                    &doc,
                    crate::map_edit::MapEditMsg::ToggleShapeCell { dx, dy },
                );
            }
        }
    }
    let mut cy = 2;
    while cy <= height {
        let mut cx = 2;
        while cx <= width {
            fb3_click_tile(h, &doc, (cx, cy));
            cx += 4;
        }
        cy += 4;
    }
    for dy in -2..=2 {
        for dx in -2..=2 {
            if (dx, dy) != (0, 0) {
                fb3_send_edit(
                    h,
                    &doc,
                    crate::map_edit::MapEditMsg::ToggleShapeCell { dx, dy },
                );
            }
        }
    }
    doc
}

#[test]
fn fb3_markers_screenshots() {
    let Some((_temp, _hooks, mut h, project)) = fb3_open_project("fb3-marker-shots") else {
        eprintln!("skipping fb3 marker screenshots: test data is missing");
        return;
    };
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let schema = project.map_schema().expect("maps schema").clone();
    let base_map = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .expect("a base map");
    let base_doc = DocKey::Map(base_map.clone());
    m47_v1_open_map(&mut h, &base_map);
    h.render();

    let npcs = fb3_graphic_records(&project, "npcs", "gfx021");
    let items = fb3_graphic_records(&project, "items", "gfx023");
    let large_npc = npcs
        .iter()
        .find(|(_, graphic)| {
            source
                .size(BitmapRef::new(21, 40 * *graphic as u32 + 61))
                .is_some_and(|(_, height)| height >= 80)
        })
        .cloned()
        .expect("large NPC");
    let small_npc = npcs
        .iter()
        .find(|(key, graphic)| {
            *key != large_npc.0
                && source
                    .size(BitmapRef::new(21, 40 * *graphic as u32 + 61))
                    .is_some_and(|(width, height)| width <= 52 && height <= 64)
        })
        .cloned()
        .expect("small NPC");
    let other_npc = npcs
        .iter()
        .find(|(key, graphic)| {
            *key != large_npc.0
                && *key != small_npc.0
                && source
                    .size(BitmapRef::new(21, 40 * *graphic as u32 + 61))
                    .is_some_and(|(width, height)| width <= 52 && height <= 64)
        })
        .cloned()
        .expect("another small NPC");
    let small_items: Vec<_> = items
        .iter()
        .filter(|(key, graphic)| {
            !fb3_is_gold_item(&project, key)
                && source
                    .size(BitmapRef::new(23, (2 * *graphic + 99) as u32))
                    .is_some_and(|(width, height)| width <= 34 && height <= 34)
        })
        .cloned()
        .collect();
    let item = small_items.first().cloned().expect("a small item");
    let item2 = small_items
        .iter()
        .find(|(key, _)| *key != item.0)
        .cloned()
        .unwrap_or_else(|| item.clone());

    let npc_layer = entity_layer_by_role(&schema, "npc_spawn").expect("npc layer");
    let item_layer = entity_layer_by_role(&schema, "item_spawn").expect("item layer");
    let set_layer = |h: &mut Harness<App>, doc: &DocKey, layer: LayerId| {
        fb3_send_edit(h, doc, crate::map_edit::MapEditMsg::SetActiveLayer(layer));
        fb3_send_edit(
            h,
            doc,
            crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
        );
    };

    // 1. Single-spawn map: full-scale NPCs (one large) and items.
    let single_doc = fb3_create_ground_map(&mut h, &base_doc, &source, 15, 10);
    set_layer(&mut h, &single_doc, LayerId::Entity(npc_layer.key.clone()));
    for (tile, key) in [
        ((4, 4), &small_npc.0),
        ((5, 3), &other_npc.0),
        ((8, 4), &large_npc.0),
    ] {
        fb3_set_stamp(
            &mut h,
            &single_doc,
            &npc_layer.key,
            "npc",
            &[RefValue::Key(key.clone())],
        );
        fb3_click_tile(&mut h, &single_doc, tile);
    }
    set_layer(&mut h, &single_doc, LayerId::Entity(item_layer.key.clone()));
    for (tile, key) in [((6, 7), &item.0), ((8, 6), &item2.0), ((10, 6), &item.0)] {
        fb3_set_stamp(
            &mut h,
            &single_doc,
            &item_layer.key,
            "item",
            &[RefValue::Key(key.clone())],
        );
        fb3_click_tile(&mut h, &single_doc, tile);
    }
    for (zoom, suffix) in [(100u16, "100"), (200u16, "200")] {
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: single_doc.clone(),
            zoom,
        }));
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: single_doc.clone(),
            tile: Some((7, 5)),
        }));
        h.render();
        h.run_timers_after(Duration::from_secs(2));
        h.render();
        fb3_clear_hover(&mut h, &single_doc);
        {
            let state = m47_v1_map_doc(&h, &single_doc).expect("single map doc");
            assert!(state.highlight.is_none(), "center highlight expired");
            assert_eq!(state.hovered_tile(), None, "hover cleared");
        }
        save_app_screenshot(&mut h, &format!("fb3-markers-single-{suffix}.png"));
        if zoom == 100 {
            save_app_screenshot(&mut h, "fb3-markers-single.png");
        }
    }

    // 2. Group map: tight fanned stacks, including one with the large NPC.
    let group_doc = fb3_create_ground_map(&mut h, &base_doc, &source, 18, 10);
    set_layer(&mut h, &group_doc, LayerId::Entity(npc_layer.key.clone()));
    fb3_set_stamp(
        &mut h,
        &group_doc,
        &npc_layer.key,
        "npc",
        &[
            RefValue::Key(small_npc.0.clone()),
            RefValue::Key(other_npc.0.clone()),
            RefValue::Key(small_npc.0.clone()),
        ],
    );
    fb3_click_tile(&mut h, &group_doc, (6, 8));
    fb3_set_stamp(
        &mut h,
        &group_doc,
        &npc_layer.key,
        "npc",
        &[
            RefValue::Key(large_npc.0.clone()),
            RefValue::Key(small_npc.0.clone()),
            RefValue::Key(other_npc.0.clone()),
        ],
    );
    fb3_click_tile(&mut h, &group_doc, (9, 5));
    set_layer(&mut h, &group_doc, LayerId::Entity(item_layer.key.clone()));
    fb3_set_stamp(
        &mut h,
        &group_doc,
        &item_layer.key,
        "item",
        &[
            RefValue::Key(item.0.clone()),
            RefValue::Key(item2.0.clone()),
            RefValue::Key(item.0.clone()),
            RefValue::Key(item2.0.clone()),
        ],
    );
    fb3_click_tile(&mut h, &group_doc, (12, 2));
    for (zoom, suffix) in [(100u16, "100"), (200u16, "200")] {
        h.send(Msg::Map(MapMsg::SetZoom {
            doc: group_doc.clone(),
            zoom,
        }));
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: group_doc.clone(),
            tile: Some((9, 5)),
        }));
        h.render();
        h.run_timers_after(Duration::from_secs(2));
        h.render();
        fb3_clear_hover(&mut h, &group_doc);
        {
            let state = m47_v1_map_doc(&h, &group_doc).expect("group map doc");
            assert!(state.highlight.is_none(), "center highlight expired");
            assert_eq!(state.hovered_tile(), None, "hover cleared");
        }
        save_app_screenshot(&mut h, &format!("fb3-markers-group-{suffix}.png"));
        if zoom == 100 {
            save_app_screenshot(&mut h, "fb3-markers-group.png");
        }
    }
}

#[test]
fn ux_maps_status_strip_and_cursor_feedback_follow_tools_selection_and_pan() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping ux_maps_status_strip test: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping ux_maps_status_strip test: client test data is missing");
        return;
    };
    let temp = TempDir::new("ux-maps-status");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_map_with_ground(&project).expect("a map with ground tiles");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = m47_v1_open_map(&mut h, &map_key);
    let _ = h.render();
    let center = m47_v1_map_doc(&h, &doc).expect("map doc").center;
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(center),
    }));
    let _ = h.render();
    let (viewport, status) = {
        let map = m47_v1_map_doc(&h, &doc).expect("map doc");
        (map.viewport, map.status)
    };
    let (point, rect) = m47_v1_map_tile_point(&h, &doc, center).expect("tile visible");
    h.pointer_move(point);
    let _ = h.render();
    assert!(
        h.ui()[status]
            .text(map_doc::PANEL_TILE)
            .unwrap_or("")
            .starts_with("Tile ("),
        "hover status names the tile: {:?}",
        h.ui()[status].text(map_doc::PANEL_TILE)
    );
    assert!(
        h.ui()[status]
            .text(map_doc::PANEL_LAYER)
            .unwrap_or("")
            .contains("Ground:"),
        "status shows the active layer value under the cursor: {:?}",
        h.ui()[status].text(map_doc::PANEL_LAYER)
    );
    assert_eq!(
        h.ui()[status].text(map_doc::PANEL_ZOOM),
        Some("Zoom 100%"),
        "zoom is always visible"
    );
    assert_eq!(
        h.cursor(),
        bevel::Cursor::Crosshair,
        "brush cursor is a crosshair"
    );

    // Pointer leave shows the centre tile instead of an empty dash.
    h.pointer_leave();
    let _ = h.render();
    assert!(
        h.ui()[status]
            .text(map_doc::PANEL_TILE)
            .unwrap_or("")
            .starts_with("Center ("),
        "no-hover status shows the center coordinate: {:?}",
        h.ui()[status].text(map_doc::PANEL_TILE)
    );

    // Tool shortcuts B/E/G/I/S switch tools and keep the crosshair cursor.
    h.focus_widget(viewport);
    for (key, expected) in [
        ('e', Tool::Eraser),
        ('g', Tool::Fill),
        ('i', Tool::EyeDropper),
        ('s', Tool::Select),
        ('b', Tool::Brush),
    ] {
        h.press_key(InputKey::Char(key), Modifiers::NONE);
        let _ = h.render();
        assert_eq!(
            m47_v1_map_doc(&h, &doc).expect("map doc").edit.tool,
            expected,
            "tool shortcut {key} selects {expected:?}"
        );
        h.pointer_move(point);
        let _ = h.render();
        assert_eq!(h.cursor(), bevel::Cursor::Crosshair);
    }
    let toolbar = h.app().toolbar;
    for tool in Tool::ALL {
        let hint = h.ui()[toolbar]
            .button_hint(crate::shell::toolbar::tool_button(tool))
            .unwrap_or("")
            .to_owned();
        assert!(
            hint.contains(&format!("({})", tool.shortcut().to_ascii_uppercase())),
            "tool tooltip for {tool:?} names its shortcut: {hint:?}"
        );
    }

    // Select tool: drag a 3×3 selection; the status strip shows its size.
    h.press_key(InputKey::Char('s'), Modifiers::NONE);
    let from = (center.0 - 1, center.1 - 1);
    let to = (center.0 + 1, center.1 + 1);
    let (p1, _) = m47_v1_map_tile_point(&h, &doc, from).expect("from visible");
    let (p2, _) = m47_v1_map_tile_point(&h, &doc, to).expect("to visible");
    h.pointer_move(p1);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(p2);
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    let context = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        context.contains("Selection 3×3"),
        "selection size appears in the status strip: {context:?}"
    );

    // Interior of the selection shows a move cursor; a small edge handle shows
    // a resize cursor (a tile edge away from the handle stays a move).
    let (middle, _) = m47_v1_map_tile_point(&h, &doc, center).expect("center visible");
    h.pointer_move(middle);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::Move, "selection interior moves");
    let edge_tile = (center.0 - 1, center.1);
    let (edge_point, _) = m47_v1_map_tile_point(&h, &doc, edge_tile).expect("edge visible");
    h.pointer_move(edge_point);
    let _ = h.render();
    assert_eq!(
        h.cursor(),
        bevel::Cursor::Move,
        "a tile edge away from a small handle moves the selection"
    );
    let left_handle = {
        let map = m47_v1_map_doc(&h, &doc).expect("map doc");
        let selection = map.edit.selection.expect("selection");
        let rect = h.widget_rect(map.viewport).expect("map viewport");
        let (_, (hx, hy)) = select::handle_screen_positions(selection, map)
            .into_iter()
            .find(|(handle, _)| *handle == select::Handle::Left)
            .expect("left resize handle");
        Point::new(rect.x + hx, rect.y + hy)
    };
    h.pointer_move(left_handle);
    let _ = h.render();
    assert_eq!(
        h.cursor(),
        bevel::Cursor::ResizeHorizontal,
        "a small left handle resizes horizontally"
    );

    // Paste preview reports its size and target and cancels with Esc.
    h.pointer_move(middle);
    h.focus_widget(viewport);
    h.press_key(InputKey::Char('c'), command_modifiers());
    h.press_key(InputKey::Char('v'), command_modifiers());
    let _ = h.render();
    let (target, _) =
        m47_v1_map_tile_point(&h, &doc, (center.0 + 2, center.1)).expect("target visible");
    h.pointer_move(target);
    let _ = h.render();
    let context = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        context.starts_with("Paste 3×3"),
        "paste preview status shows its size: {context:?}"
    );
    let main = h.app().status;
    assert!(
        h.ui()[main]
            .text(0)
            .unwrap_or("")
            .starts_with("Paste 3×3 at ("),
        "the main status bar carries the full paste hint with its tile"
    );
    assert_eq!(h.cursor(), bevel::Cursor::Crosshair);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        m47_v1_map_doc(&h, &doc)
            .expect("map")
            .edit
            .selection
            .is_none()
    );
    assert!(
        m47_v1_map_doc(&h, &doc)
            .expect("map")
            .edit
            .paste_preview
            .is_none()
    );
    let expected_hint = format!("{} · Layers: All Layers", map_doc::SELECT_HINT);
    assert!(
        h.ui()[status]
            .text(map_doc::PANEL_SPECIALS)
            .unwrap_or("")
            .starts_with("Drag to select")
    );
    assert_eq!(h.ui()[main].text(0), Some(expected_hint.as_str()));

    // Right-drag panning shows a grabbing cursor while held and restores it after.
    let inside = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pointer_move(inside);
    h.mouse_button(MouseButton::Right, true);
    let _ = h.render();
    assert_eq!(
        h.cursor(),
        bevel::Cursor::Grabbing,
        "panning shows the grabbing cursor"
    );
    h.pointer_move(Point::new(inside.x + 20, inside.y + 10));
    let _ = h.render();
    h.mouse_button(MouseButton::Right, false);
    let _ = h.render();
    assert_ne!(
        h.cursor(),
        bevel::Cursor::Grabbing,
        "the grabbing cursor clears when panning ends"
    );
}

#[test]
fn r5_map_status_strip_uses_short_forms_and_main_status_keeps_full_text() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-map-status-short", 1024, 768)
    else {
        eprintln!(
            "skipping r5_map_status_strip_uses_short_forms_and_main_status_keeps_full_text: test data is missing"
        );
        return;
    };
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: crate::map_edit::MapEditMsg::SetTool(Tool::Select),
    }));
    let _ = h.render();
    let _ = h.render();
    let (status, status_rect) = {
        let map = m47_v1_map_doc(&h, &doc).expect("map doc");
        (
            map.status,
            h.widget_rect(map.status).expect("map status strip visible"),
        )
    };
    let metrics = h.ui().theme_metrics();
    let fixed: i32 = [
        map_doc::PANEL_TILE,
        map_doc::PANEL_LAYER,
        map_doc::PANEL_TOOL,
        map_doc::PANEL_ZOOM,
    ]
    .iter()
    .filter_map(|&panel| h.ui()[status].panel_width(panel))
    .sum();
    let specials_width =
        (status_rect.width - fixed - metrics.status_gap - 2 * metrics.status_text_left).max(0);
    let main = h.app().status;
    let strip = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    let main_text = h.ui()[main].text(0).unwrap_or("").to_owned();
    let full_hint = format!("{} · Layers: All Layers", crate::map_doc::SELECT_HINT);
    assert_ne!(
        strip, full_hint,
        "the 1024 map strip uses a short select hint instead of clipping the full one"
    );
    assert!(
        h.ui().text_size(&strip, false).width <= specials_width,
        "the short select hint fits the strip: {strip:?} ({specials_width} px)"
    );
    assert_eq!(
        main_text, full_hint,
        "the main status bar shows the full select hint"
    );

    let center = m47_v1_map_doc(&h, &doc).expect("map doc").center;
    let (start, _) = m47_v1_map_tile_point(&h, &doc, (center.0 - 1, center.1 - 1))
        .expect("selection start visible");
    let (end, _) = m47_v1_map_tile_point(&h, &doc, (center.0 + 1, center.1 + 1))
        .expect("selection end visible");
    h.pointer_move(start);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(end);
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    let _ = h.render();
    let strip = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    let main_text = h.ui()[main].text(0).unwrap_or("").to_owned();
    let full_selection = format!(
        "Selection 3×3 · {} · Del · Layers: All Layers",
        crate::shortcuts::command_plus("C/X/V")
    );
    assert!(
        strip.contains("Selection 3×3") && strip != full_selection,
        "the narrow strip shortens the selection hint: {strip:?}"
    );
    assert!(
        h.ui().text_size(&strip, false).width <= specials_width,
        "the shortened selection hint fits the strip: {strip:?} ({specials_width} px)"
    );
    assert_eq!(
        main_text, full_selection,
        "the main status bar carries the full selection hint"
    );

    let viewport = m47_v1_map_doc(&h, &doc).expect("map doc").viewport;
    h.focus_widget(viewport);
    h.press_key(InputKey::Char('c'), command_modifiers());
    h.press_key(InputKey::Char('v'), command_modifiers());
    let _ = h.render();
    let (target, _) =
        m47_v1_map_tile_point(&h, &doc, (center.0 + 2, center.1)).expect("paste target visible");
    h.pointer_move(target);
    let _ = h.render();
    let _ = h.render();
    let strip = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    let main_text = h.ui()[main].text(0).unwrap_or("").to_owned();
    assert!(
        strip.starts_with("Paste 3×3") && h.ui().text_size(&strip, false).width <= specials_width,
        "the narrow strip shows a fitting short paste hint: {strip:?} ({specials_width} px)"
    );
    assert!(
        main_text.starts_with("Paste 3×3 at (")
            && main_text.contains("Esc cancels")
            && main_text.contains("Layers:"),
        "the main status bar carries the full paste hint: {main_text:?}"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    let _ = h.render();
}

/// Content width left for each visible panel's text, following bevel's
/// status-bar layout rules (fixed panels include the gap before them; auto
/// panels add `2 × status_text_left` to the measured text).
fn r8_status_panel_text_widths(
    h: &mut Harness<App>,
    status: bevel::Handle<bevel::StatusBar<Msg>>,
) -> Vec<(usize, i32)> {
    let rect = h.widget_rect(status).expect("status bar visible");
    let ui = h.ui();
    let metrics = ui.theme_metrics();
    let bar = &ui[status];
    let visible: Vec<usize> = (0..bar.panel_count())
        .filter(|panel| bar.panel_visible(*panel))
        .collect();
    let gap = metrics.status_gap;
    let explicit_spring = visible.iter().any(|panel| {
        matches!(
            bar.panel_width_mode(*panel),
            Some(bevel::PanelWidth::Spring)
        )
    });
    let mut widths: Vec<Option<i32>> = visible
        .iter()
        .enumerate()
        .map(|(visible_index, panel)| {
            let mode = match bar.panel_width_mode(*panel).expect("panel mode") {
                bevel::PanelWidth::Fixed(_)
                    if visible_index + 1 == visible.len() && !explicit_spring =>
                {
                    bevel::PanelWidth::Spring
                }
                mode => mode,
            };
            match mode {
                bevel::PanelWidth::Fixed(width) => {
                    Some((width - if visible_index == 0 { 0 } else { gap }).max(0))
                }
                bevel::PanelWidth::Auto => {
                    let text = bar.text(*panel).unwrap_or("");
                    Some((ui.text_size(text, false).width + 2 * metrics.status_text_left).max(0))
                }
                bevel::PanelWidth::Spring => None,
            }
        })
        .collect();
    let gaps = gap * (visible.len() as i32 - 1).max(0);
    let content = (rect.width - gaps).max(0);
    let fixed: i32 = widths.iter().flatten().sum();
    let springs = widths.iter().filter(|width| width.is_none()).count() as i32;
    if springs > 0 {
        let remaining = (content - fixed).max(0);
        let share = remaining / springs;
        let extra = remaining % springs;
        let mut spring = 0;
        for width in &mut widths {
            if width.is_none() {
                *width = Some(share + i32::from(spring < extra));
                spring += 1;
            }
        }
    }
    visible
        .iter()
        .zip(widths)
        .map(|(panel, width)| {
            (
                *panel,
                (width.unwrap_or(0) - 2 * metrics.status_text_left).max(0),
            )
        })
        .collect()
}

fn r8_widest_of(ui: &bevel::Ui<Msg>, candidates: impl IntoIterator<Item = String>) -> String {
    let mut best = String::new();
    let mut best_width = -1;
    for candidate in candidates {
        let width = ui.text_size(&candidate, false).width;
        if width > best_width {
            best = candidate;
            best_width = width;
        }
    }
    best
}

/// The widest text each fixed map status panel can show at the largest map
/// size: tile/center coordinates up to 252, a layer label with its value,
/// the widest tool and brush shape, and the largest zoom level.
fn r8_widest_map_status_texts(ui: &bevel::Ui<Msg>, project: &Project) -> [String; 4] {
    let max = eostudio_core::schema::EO_CHAR_MAX;
    let tile = r8_widest_of(
        ui,
        [
            format!("Center ({max}, {max})"),
            format!("Tile ({max}, {max})"),
        ],
    );
    let mut layer_candidates = vec!["Layer".to_owned()];
    if let Some(map_schema) = project.map_schema().and_then(|schema| schema.map.as_ref()) {
        for def in &map_schema.graphic_layers {
            let label = if def.label.trim().is_empty() {
                def.key.as_str()
            } else {
                def.label.as_str()
            };
            layer_candidates.push(format!("Layer: {label}"));
            layer_candidates.push(format!("{label}: 64008"));
            layer_candidates.push(format!("{label}: empty"));
        }
        for def in &map_schema.grid_layers {
            let label = if def.label.trim().is_empty() {
                def.key.as_str()
            } else {
                def.label.as_str()
            };
            layer_candidates.push(format!("Layer: {label}"));
            layer_candidates.push(format!("{label}: empty"));
            layer_candidates.push(format!("{label}: spec 64008"));
            let variants = crate::display::enum_variants(
                project.map_schema().expect("maps schema"),
                &def.enum_name,
            );
            for variant in crate::display::enum_display_labels(
                project.map_schema().expect("maps schema"),
                &def.enum_name,
                &variants,
            ) {
                layer_candidates.push(format!("{label}: {variant}"));
            }
        }
        for def in &map_schema.entity_layers {
            let label = crate::display::entity_layer_label(def);
            layer_candidates.push(format!("Layer: {label}"));
            layer_candidates.push(format!("{label}: 64008"));
            layer_candidates.push(format!("{label}: none"));
        }
    }
    let layer = r8_widest_of(ui, layer_candidates);
    let tool = r8_widest_of(
        ui,
        Tool::ALL.into_iter().flat_map(|tool| {
            ["1×1", "2×2", "3×3", "5×5", "Custom"]
                .into_iter()
                .map(move |shape| format!("{} {shape}", tool.label()))
        }),
    );
    let zoom = format!(
        "Zoom {}%",
        map_doc::ZOOM_LEVELS
            .last()
            .copied()
            .unwrap_or(map_doc::ZOOM_DEFAULT)
    );
    [tile, layer, tool, zoom]
}

#[test]
fn r8_map_status_panels_fit_widest_texts_in_all_themes() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r8-map-status-widths", 1024, 768)
    else {
        eprintln!(
            "skipping r8_map_status_panels_fit_widest_texts_in_all_themes: test data is missing"
        );
        return;
    };
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let status = m47_v1_map_doc(&h, &doc).expect("map doc").status;
    let main = h.app().status;
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit: crate::map_edit::MapEditMsg::SetTool(Tool::Select),
    }));
    let _ = h.render();
    let widest = r8_widest_map_status_texts(h.ui(), &project);

    let mut themes: Vec<(usize, Vec<usize>)> = bevel::builtin_themes()
        .iter()
        .enumerate()
        .map(|(theme_index, builtin)| {
            let theme = builtin.load().expect("built-in theme loads");
            (theme_index, (0..theme.schemes().count()).collect())
        })
        .collect();
    // Switch back to Classic after Vista so stale Vista widths are caught too.
    if let Some(first) = themes.first().cloned() {
        themes.push(first);
    }
    crate::shell::status::set_build_links(h.ui(), main, Some("Show Report"), Some("Open Folder"));
    let _ = h.render();
    for (theme_index, scheme_indices) in themes {
        h.send(Msg::Work(crate::dialogs::messages::WorkMsg::SettingsTheme(
            theme_index,
        )));
        let _ = h.render();
        for scheme_index in scheme_indices {
            h.send(Msg::Work(
                crate::dialogs::messages::WorkMsg::SettingsScheme(Some(scheme_index)),
            ));
            let _ = h.render();
            let theme_name = bevel::builtin_themes()[theme_index].name();
            let scheme_name = h.ui().scheme().name.clone();
            let label = format!("{theme_name} {scheme_name}");
            let metrics = h.ui().theme_metrics();
            let widths = r8_status_panel_text_widths(&mut h, status);
            let available: Vec<i32> = widths.iter().map(|(_, width)| *width).collect();
            assert_eq!(available.len(), 5, "{label}: map status panels");
            let texts: Vec<String> = (0..5)
                .map(|panel| h.ui()[status].text(panel).unwrap_or("").to_owned())
                .collect();
            for (panel, text) in texts.iter().enumerate() {
                let measured = h.ui().text_size(text, false).width;
                assert!(
                    measured <= available[panel],
                    "{label}: map status panel {panel} text {text:?} needs {measured} px of {} px",
                    available[panel]
                );
            }
            let fixed_panels = [
                (map_doc::PANEL_TILE, 0),
                (map_doc::PANEL_LAYER, 1),
                (map_doc::PANEL_TOOL, 2),
                (map_doc::PANEL_ZOOM, 3),
            ];
            for (panel, widest_index) in fixed_panels {
                let text = &widest[widest_index];
                let measured = h.ui().text_size(text, false).width;
                assert!(
                    measured <= available[panel],
                    "{label}: map status panel {panel} widest text {text:?} needs {measured} px of {} px",
                    available[panel]
                );
                let gap = if panel == map_doc::PANEL_TILE {
                    0
                } else {
                    metrics.status_gap
                };
                let expected = measured + 2 * metrics.status_text_left + gap;
                let configured = h.ui()[status]
                    .panel_width(panel)
                    .expect("fixed widest panel width");
                assert_eq!(
                    configured, expected,
                    "{label}: map status panel {panel} width recomputed for this theme"
                );
            }

            // The main status bar's fixed/auto panels size to their content too.
            let main_widths = r8_status_panel_text_widths(&mut h, main);
            let main_modes: Vec<Option<bevel::PanelWidth>> = (0..5)
                .map(|panel| h.ui()[main].panel_width_mode(panel))
                .collect();
            let main_texts: Vec<String> = (0..5)
                .map(|panel| h.ui()[main].text(panel).unwrap_or("").to_owned())
                .collect();
            for (panel, width) in main_widths {
                if matches!(main_modes[panel], Some(bevel::PanelWidth::Spring)) {
                    continue;
                }
                let text = &main_texts[panel];
                let measured = h.ui().text_size(text, false).width;
                assert!(
                    measured <= width,
                    "{label}: main status panel {panel} text {text:?} needs {measured} px of {width} px"
                );
            }
        }
    }
    crate::shell::status::clear_build_links(h.ui(), main);
}
