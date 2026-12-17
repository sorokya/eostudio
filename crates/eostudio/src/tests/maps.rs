use super::harness::*;
use crate::map_edit::layers::LayerId;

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
    let after_toggle = {
        let vp = h.app().documents[index].map.as_ref().unwrap().viewport;
        h.ui()[vp].renderer().scene().sprites.len()
    };
    assert!(
        after_toggle < initial_sprites,
        "hiding ground reduces sprites: {initial_sprites} -> {after_toggle}"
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
    assert_eq!(zoomed.zoom, 200);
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
    h.hold(Modifiers::CTRL);
    h.wheel(wheel, 1);
    h.hold(Modifiers::NONE);
    let zoomed = h.app().documents[index].map.as_ref().unwrap();
    assert_eq!(zoomed.zoom, 200);
    assert_eq!(
        zoomed.tile_at_point(((wheel.x - rect.x), (wheel.y - rect.y))),
        tile_before,
        "Ctrl+wheel keeps the world tile under the pointer"
    );

    // View menu zoom commands step through every level; Ctrl+0 resets to 100%.
    for expected in [300u16, 400, 400] {
        h.send(Msg::View(ViewMsg::MapZoomIn));
        assert_eq!(
            h.app().documents[index].map.as_ref().unwrap().zoom,
            expected
        );
    }
    for expected in [300u16, 200, 100, 50, 25, 25] {
        h.send(Msg::View(ViewMsg::MapZoomOut));
        assert_eq!(
            h.app().documents[index].map.as_ref().unwrap().zoom,
            expected
        );
    }
    h.send(Msg::View(ViewMsg::MapZoomActual));
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    h.send(Msg::View(ViewMsg::MapZoomIn));
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 200);
    h.focus_widget(viewport);
    h.press_key(BevelKey::Char('0'), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        100,
        "Ctrl+0 returns to actual size"
    );
    h.press_key(BevelKey::Char('='), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        200,
        "Ctrl+= zooms in"
    );
    h.press_key(BevelKey::Char('-'), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        100,
        "Ctrl+- zooms out"
    );
    h.press_key(BevelKey::Char('+'), Modifiers::CTRL);
    assert_eq!(
        h.app().documents[index].map.as_ref().unwrap().zoom,
        200,
        "Ctrl++ zooms in"
    );
    h.press_key(BevelKey::Char('0'), Modifiers::CTRL);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    let zoom_label = h.app().documents[index].map.as_ref().unwrap().zoom_label;
    assert_eq!(h.ui()[zoom_label].caption(), "100%");
    let zoom_out = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .zoom_out_button;
    let zoom_in = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .zoom_in_button;
    let zoom_reset = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .zoom_reset_button;
    h.click_widget(zoom_out);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 50);
    h.click_widget(zoom_reset);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);
    h.click_widget(zoom_in);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 200);

    // At 200% a drag still moves the content by exactly the dragged pixels.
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
    h.click_widget(zoom_reset);
    assert_eq!(h.app().documents[index].map.as_ref().unwrap().zoom, 100);

    // Turning animation off stops the viewport redraws and freezes tiles on frame 0.
    let animate = h.app().documents[index]
        .map
        .as_ref()
        .unwrap()
        .animate_button;
    h.click_widget(animate);
    assert!(!h.app().documents[index].map.as_ref().unwrap().animate);
    assert!(!h.ui()[viewport].is_animating());
    h.click_widget(animate);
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
    assert!(
        h.ui()[viewport].hint_text().starts_with("Warp to "),
        "hover hint shows the destination map and tile: {}",
        h.ui()[viewport].hint_text()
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
            .contains("Warp ->")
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
        "destination map centred on tile"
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
    let scratch = Path::new("/tmp/claude-1000/s/063824200243/scratchpad");
    fs::create_dir_all(scratch).expect("create scratch directory");
    h.render()
        .save_png(&scratch.join("a9-map.png"))
        .expect("save a9-map.png");
    eprintln!(
        "a9-map.png: map {} ({}) centre {:?}",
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
        assert!(
            !fitted.is_empty(),
            "stacked spawns draw a centred fitted marker ({count} entries)"
        );
        let badge = eostudio_render::map::stack_badge_ref(count);
        assert!(
            scene.sprites.iter().any(|sprite| sprite.src == badge),
            "stacked spawns show a {count} count badge"
        );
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
    let specs_button = h.app().documents[doc_index(&h, &specs_doc)]
        .map
        .as_ref()
        .unwrap()
        .specs_button;
    h.click_widget(specs_button);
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
    let (grid_button, specs_button) = {
        let map = h.app().documents[source_index]
            .map
            .as_ref()
            .expect("source map state");
        (map.grid_button, map.specs_button)
    };
    h.click_widget(grid_button);
    h.click_widget(specs_button);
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
    h.double_click(warp_click);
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
    let third_grid = third_map.grid_button;
    h.click_widget(third_grid);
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
    fs::write(project_dir.join("schema/maps.toml"), source.as_bytes())
        .expect("write custom maps schema");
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
    let hint = h.ui()[palette_canvas].hint_text().to_owned();
    assert!(
        hint.contains("Chair Down") || !hint.is_empty(),
        "hovering a spec tile shows its name: {hint:?}"
    );
    save_app_screenshot(&mut h, "fb2-render-specs-palette.png");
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
    let specs_button = m47_v1_map_doc(&h, &specs_doc)
        .expect("specs map document")
        .specs_button;
    if !h.ui()[specs_button].is_checked() {
        h.click_widget(specs_button);
    }
    h.render();
    save_app_screenshot(&mut h, "fb2-render-map-specs.png");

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
fn fb2_render_markers_centred_on_tile_diamond_pixel_test() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb2-render marker centring: test data is missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb2-render marker centring: client test data is missing");
        return;
    };
    let temp = TempDir::new("fb2-render-centre");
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
    map_model::set_map_name(&mut map, &schema, "Marker centre");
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
    let image = eostudio_render::rasterise(&scene, &source, 620, 300, camera);
    let zoom = f64::from(camera.zoom_percent()) / 100.0;
    for (index, tile) in tiles.iter().enumerate() {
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
            "marker {index} at {tile:?}: bbox centre ({center_x}, {center_y}) vs tile centre ({expected_x}, {expected_y})"
        );
    }
}
