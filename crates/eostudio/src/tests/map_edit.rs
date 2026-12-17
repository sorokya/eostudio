use super::harness::*;
use crate::map_edit::{MapEditMsg, layers::LayerId, palette, tools::Tool};

fn open_fixture(label: &str) -> Option<(TempDir, TestHooks, Harness<App>, Key)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_map_with_ground(&project)
        .or_else(|| find_town_map(&project))
        .expect("a map");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    m47_v1_open_map(&mut h, &map_key);
    h.render();
    Some((temp, hooks, h, map_key))
}

fn send_edit(h: &mut Harness<App>, doc: &DocKey, edit: MapEditMsg) {
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }));
    let _ = h.render();
}

fn send_layer(h: &mut Harness<App>, doc: &DocKey, layer: LayerId) {
    send_edit(h, doc, MapEditMsg::SetActiveLayer(layer));
}

fn send_tool(h: &mut Harness<App>, doc: &DocKey, tool: Tool) {
    send_edit(h, doc, MapEditMsg::SetTool(tool));
}

fn map_doc_at<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::map_doc::MapDocument {
    m47_v1_map_doc(h, doc).expect("map document open")
}

fn center_tile(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) -> (Point, bevel::Rect) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    h.render();
    let map = map_doc_at(h, doc);
    let rect = h.widget_rect(map.viewport).expect("map viewport");
    let (sx, sy) = map.tile_screen_point(tile);
    (Point::new(rect.x + sx, rect.y + sy), rect)
}

fn click_tile(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    let (point, rect) = center_tile(h, doc, tile);
    assert!(
        point.x >= rect.x && point.x < rect.right() && point.y >= rect.y && point.y < rect.bottom(),
        "tile {tile:?} visible at {point:?} in {rect:?}"
    );
    h.click(point);
    h.render();
}

fn click_layer_point(h: &mut Harness<App>, doc: &DocKey, index: usize, toggle: bool) {
    let canvas = map_doc_at(h, doc)
        .layers_ui
        .as_ref()
        .expect("layer list")
        .canvas;
    let rect = h.widget_rect(canvas).expect("layer canvas visible");
    let x = if toggle {
        crate::map_edit::layers::TOGGLE_X + 6
    } else {
        crate::map_edit::layers::TOGGLE_ZONE + 20
    };
    let y = crate::map_edit::layers::HEADER_HEIGHT
        + index as i32 * crate::map_edit::layers::ROW_HEIGHT
        + crate::map_edit::layers::ROW_HEIGHT / 2;
    h.click(Point::new(rect.x + x, rect.y + y));
    h.render();
}

fn click_layer_toggle(h: &mut Harness<App>, doc: &DocKey, index: usize) {
    click_layer_point(h, doc, index, true);
}

fn click_layer_name(h: &mut Harness<App>, doc: &DocKey, index: usize) {
    click_layer_point(h, doc, index, false);
}

fn project_map(h: &Harness<App>, key: &Key) -> map_model::MapDocument {
    h.app()
        .open
        .as_ref()
        .expect("project open")
        .project
        .map_documents
        .get(key)
        .cloned()
        .expect("map")
}

fn create_small_map(h: &mut Harness<App>, existing_doc: &DocKey, width: i32, height: i32) -> Key {
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let command = edit::create_map_command(&project, width, height).expect("create map command");
    let Command::CreateMap { key, .. } = &command else {
        panic!("create_map_command returns CreateMap");
    };
    let key = key.clone();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: existing_doc.clone(),
        command,
        coalesce: false,
    }));
    h.render();
    m47_v1_open_map(h, &key);
    h.render();
    key
}

#[test]
fn m7_b1_layer_list_and_palette_follow_active_layer() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m7-b1-layers") else {
        eprintln!("skipping map edit layer test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema");
    let map_schema = schema.map.as_ref().expect("map schema");
    let expected_layers = map_schema.graphic_layers.len()
        + map_schema.grid_layers.len()
        + map_schema.entity_layers.len();
    {
        let map = map_doc_at(&h, &doc);
        assert_eq!(map.layer_entries.len(), expected_layers);
        assert_eq!(
            map.layer_entries[0].id,
            LayerId::Graphic(map_schema.graphic_layers[0].key.clone())
        );
        assert!(h.app().palette_dock.is_some());
        assert!(map.layers_ui.is_some());
        assert_eq!(map.edit.tool, Tool::Brush);
    }

    // Active graphic layer -> dense tile palette canvas is present.
    {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        assert!(palette.canvas.is_some());
        assert!(palette.list.is_none());
    }
    // Switch to the grid layer -> grid palette follows.
    let grid_key = map_schema.grid_layers[0].key.clone();
    send_layer(&mut h, &doc, LayerId::Grid(grid_key.clone()));
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Grid(grid_key.clone())
    );
    assert!(h.app().palette_dock.as_ref().unwrap().list.is_some());

    // Switch to an entity layer -> entity properties form is shown.
    let entity_key = map_schema.entity_layers[0].key.clone();
    send_layer(&mut h, &doc, LayerId::Entity(entity_key.clone()));
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Entity(entity_key.clone())
    );
    assert!(h.app().palette_dock.as_ref().unwrap().list.is_some());

    // Visibility checkbox is independent from the active layer; hiding ground
    // hides ground sprites while the active layer stays selected.
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    let viewport = map_doc_at(&h, &doc).viewport;
    let before = h.ui()[viewport].renderer().scene().sprites.len();
    click_layer_toggle(&mut h, &doc, 0);
    let after = h.ui()[viewport].renderer().scene().sprites.len();
    assert!(
        after < before,
        "visibility checkbox hides the ground layer: {before} -> {after}"
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Graphic("ground".to_owned())
    );
    click_layer_toggle(&mut h, &doc, 0);
}

fn paint_via_tile(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) -> map_model::MapDocument {
    let (point, _) = center_tile(h, doc, tile);
    h.click(point);
    h.render();
    let key = match doc {
        DocKey::Map(key) => key.clone(),
        _ => panic!("map doc"),
    };
    project_map(h, &key)
}

#[test]
fn m7_b1_every_tool_on_graphic_grid_and_entity_layers() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-b1-tools") else {
        eprintln!("skipping map edit tools test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let small_key = create_small_map(&mut h, &base_doc, 5, 5);
    let doc = DocKey::Map(small_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema");
    let map_schema = schema.map.as_ref().expect("map schema");

    // ---- Graphic layer: Brush, Eraser, Fill, Eye Dropper ----
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    let tile = (2, 2);
    let map = paint_via_tile(&mut h, &doc, tile);
    assert_eq!(map_model::graphic_cell(&map, "ground", 2, 2), Some(7));

    // Eraser clears the cell.
    send_tool(&mut h, &doc, Tool::Eraser);
    let map = paint_via_tile(&mut h, &doc, tile);
    assert_eq!(map_model::graphic_cell(&map, "ground", 2, 2), None);

    // Fill: set a brush value, then flood-fill the empty region.
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 9,
        },
    );
    // Paint a single different cell to break the region, then fill the rest.
    let barrier = (3, 2);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 11,
        },
    );
    paint_via_tile(&mut h, &doc, barrier);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 9,
        },
    );
    send_tool(&mut h, &doc, Tool::Fill);
    click_tile(&mut h, &doc, (0, 0));
    let map = project_map(&h, &small_key);
    assert_eq!(map_model::graphic_cell(&map, "ground", 0, 0), Some(9));
    assert_eq!(map_model::graphic_cell(&map, "ground", 5, 5), Some(9));
    assert_eq!(
        map_model::graphic_cell(&map, "ground", 3, 2),
        Some(11),
        "fill stops at a different cell"
    );
    assert_eq!(
        map_model::graphic_cell(&map, "ground", 6, 5),
        None,
        "fill stays within map bounds"
    );

    // Eye Dropper loads the clicked cell's graphic into the palette.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 9,
        },
    );
    send_tool(&mut h, &doc, Tool::EyeDropper);
    click_tile(&mut h, &doc, barrier);
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("ground"),
        11,
        "eye dropper picks graphic 11"
    );

    // ---- Grid (spec) layer: Brush, Eraser, Fill, Eye Dropper ----
    let grid_key = map_schema.grid_layers[0].key.clone();
    send_layer(&mut h, &doc, LayerId::Grid(grid_key.clone()));
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: grid_key.clone(),
            value: 9, // chest
        },
    );
    let map = paint_via_tile(&mut h, &doc, tile);
    assert_eq!(
        map_model::enum_value_i32(
            schema,
            &map_schema.grid_layers[0].enum_name,
            &map_model::grid_cell(&map, &grid_key, 2, 2).expect("grid cell")
        ),
        9
    );
    send_tool(&mut h, &doc, Tool::Eraser);
    let map = paint_via_tile(&mut h, &doc, tile);
    assert!(map_model::grid_cell(&map, &grid_key, 2, 2).is_none());

    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: grid_key.clone(),
            value: 16, // bank vault
        },
    );
    paint_via_tile(&mut h, &doc, (1, 1));
    send_tool(&mut h, &doc, Tool::Fill);
    click_tile(&mut h, &doc, (0, 0));
    let map = project_map(&h, &small_key);
    assert!(
        map_model::grid_cell(&map, &grid_key, 5, 5).is_some(),
        "grid fill covers the bounds"
    );

    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: grid_key.clone(),
            value: 9,
        },
    );
    send_tool(&mut h, &doc, Tool::EyeDropper);
    click_tile(&mut h, &doc, (1, 1));
    assert_eq!(
        map_doc_at(&h, &doc).edit.grid_selected(&grid_key),
        16,
        "eye dropper picks grid enum value"
    );

    // ---- Entity layer: Brush, Eraser, Fill, Eye Dropper ----
    let npc_layer = entity_layer_by_role(schema, "npc_spawn")
        .expect("npc spawn layer")
        .key
        .clone();
    let npc_keys: Vec<Key> = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .take(2)
        .cloned()
        .collect();
    assert!(npc_keys.len() >= 2, "test data has at least two NPCs");
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_keys[0].clone()),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: npc_layer.clone(),
            path: "amount".to_owned(),
            value: 3,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    let map = paint_via_tile(&mut h, &doc, tile);
    let records =
        map_model::entity_cell_records(&map, schema.entity_layer(&npc_layer).expect("layer"), 2, 2);
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].get("npc"),
        Some(&Value::Ref(RefValue::Key(npc_keys[0].clone())))
    );
    assert_eq!(records[0].get("amount"), Some(&Value::Int(3)));

    send_tool(&mut h, &doc, Tool::Eraser);
    let map = paint_via_tile(&mut h, &doc, tile);
    assert!(
        map_model::entity_cell_records(&map, schema.entity_layer(&npc_layer).expect("layer"), 2, 2)
            .is_empty()
    );

    // Entity fill: fill the empty map region with the current stamp.
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: npc_layer.clone(),
            path: "amount".to_owned(),
            value: 2,
        },
    );
    paint_via_tile(&mut h, &doc, (1, 1));
    send_tool(&mut h, &doc, Tool::Fill);
    click_tile(&mut h, &doc, (0, 0));
    let map = project_map(&h, &small_key);
    let layer_def = schema.entity_layer(&npc_layer).expect("layer");
    assert!(
        !map_model::entity_cell_records(&map, layer_def, 5, 5).is_empty(),
        "entity fill covers bounds"
    );

    // Eye dropper loads the clicked tile's entity records into the stamp.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_keys[1].clone()),
        },
    );
    send_tool(&mut h, &doc, Tool::EyeDropper);
    click_tile(&mut h, &doc, (1, 1));
    let stamp = map_doc_at(&h, &doc).edit.stamp(&npc_layer).expect("stamp");
    assert_eq!(
        stamp.records[0].get("npc"),
        Some(&Value::Ref(RefValue::Key(npc_keys[0].clone()))),
        "eye dropper loads the tile's entity into the stamp"
    );
    assert_eq!(stamp.records[0].get("amount"), Some(&Value::Int(2)));
}

#[test]
fn m7_b1_brush_shape_fill_bounds_and_stack_overwrite() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-b1-shape") else {
        eprintln!("skipping map edit shape test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let small_key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(small_key.clone());
    let schema = {
        let project = h.app().open.as_ref().expect("open").project.clone();
        project.map_schema().expect("schema").clone()
    };

    // 5x5 shape: default centre plus right, down-right, up-left and down.
    for (dx, dy) in [(1, 0), (1, 1), (-1, -1), (0, 1)] {
        send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx, dy });
    }
    assert_eq!(
        map_doc_at(&h, &doc).edit.shape.offsets().len(),
        5,
        "default centre plus four toggled cells"
    );
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 5,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    let center = (3, 3);
    let map = paint_via_tile(&mut h, &doc, center);
    for (dx, dy) in [(0, 0), (1, 0), (1, 1), (-1, -1), (0, 1)] {
        assert_eq!(
            map_model::graphic_cell(&map, "ground", center.0 + dx, center.1 + dy),
            Some(5),
            "shape cell ({dx}, {dy}) painted"
        );
    }
    assert_eq!(
        map_model::graphic_cell(&map, "ground", center.0 - 1, center.1),
        None,
        "unselected neighbour untouched"
    );

    // Eraser uses the same shape.
    send_tool(&mut h, &doc, Tool::Eraser);
    let map = paint_via_tile(&mut h, &doc, center);
    for (dx, dy) in [(0, 0), (1, 0), (1, 1), (-1, -1), (0, 1)] {
        assert_eq!(
            map_model::graphic_cell(&map, "ground", center.0 + dx, center.1 + dy),
            None,
            "eraser clears shape cell ({dx}, {dy})"
        );
    }

    // Stack overwrite: paint a two-record stack, then repaint with one record.
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn")
        .key
        .clone();
    let npc_keys: Vec<Key> = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .take(2)
        .cloned()
        .collect();
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.clone()));
    send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx: 1, dy: 0 });
    send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx: 0, dy: 1 });
    send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx: -1, dy: -1 });
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_keys[0].clone()),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::AddStampRecord {
            layer: npc_layer.clone(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectStamp {
            layer: npc_layer.clone(),
            index: 1,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_keys[1].clone()),
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    let tile = (2, 2);
    let map = paint_via_tile(&mut h, &doc, tile);
    let layer_def = schema.entity_layer(&npc_layer).expect("layer");
    assert_eq!(
        map_model::entity_cell_records(&map, layer_def, tile.0, tile.1).len(),
        2,
        "stack stamp paints both records"
    );

    // Remove one stamp record and repaint the same tile: the tile's stack is
    // replaced by the stamp's single record.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::RemoveStampRecord {
            layer: npc_layer.clone(),
            index: 1,
        },
    );
    let map = paint_via_tile(&mut h, &doc, tile);
    let records = map_model::entity_cell_records(&map, layer_def, tile.0, tile.1);
    assert_eq!(records.len(), 1, "painting overwrites the tile's stack");
    assert_eq!(
        records[0].get("npc"),
        Some(&Value::Ref(RefValue::Key(npc_keys[0].clone())))
    );
}

#[test]
fn m7_b1_undo_redo_exact_and_save_line_diff() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m7-b1-undo-save") else {
        eprintln!("skipping map edit undo/save test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let map_path = {
        let root = h.app().open.as_ref().expect("open").path.clone();
        root.join(format!("maps/{}.toml", map_key.as_str()))
    };
    let before_tree = tree_contents(upload_root(&h));
    let before_map = project_map(&h, &map_key);
    let center = map_doc_at(&h, &doc).center;
    // A 3-cell stroke in one drag: click, drag, release.
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 13,
        },
    );
    let (point, _rect) = center_tile(&mut h, &doc, center);
    h.pointer_move(point);
    h.pointer_down();
    h.pointer_move(Point::new(point.x + 32, point.y + 16));
    h.pointer_up();
    h.render();
    let after_map = project_map(&h, &map_key);
    assert_ne!(after_map, before_map, "stroke changed the map");
    {
        let index = doc_index(&h, &doc);
        let document = &h.app().documents[index];
        assert_eq!(document.undo.len(), 1, "one undo command per stroke");
        assert!(matches!(
            document.undo.undo_command(),
            Some(Command::Composite(_))
        ));
    }

    // Undo restores the exact map; redo restores the edited map.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.render();
    assert_eq!(project_map(&h, &map_key), before_map, "undo is exact");
    h.send(Msg::Menu(MenuMsg::Redo));
    h.render();
    assert_eq!(project_map(&h, &map_key), after_map, "redo is exact");

    // Save writes only this map's TOML, with a small line-level diff.
    h.send(Msg::Menu(MenuMsg::Save));
    h.render();
    let root = upload_root(&h);
    let after_tree = tree_contents(root);
    assert_eq!(
        before_tree.keys().collect::<Vec<_>>(),
        after_tree.keys().collect::<Vec<_>>(),
        "save adds/removes no files"
    );
    for (path, bytes) in &before_tree {
        if *path == format!("maps/{}.toml", map_key.as_str()) {
            continue;
        }
        assert_eq!(
            after_tree.get(path),
            Some(bytes),
            "unrelated project file {path} changed"
        );
    }
    let rel = format!("maps/{}.toml", map_key.as_str());
    let old_text = String::from_utf8(before_tree[&rel].clone()).expect("map TOML UTF-8");
    let new_text = String::from_utf8(after_tree[&rel].clone()).expect("map TOML UTF-8");
    assert!(map_path.exists());
    assert_ne!(old_text, new_text);
    let old_lines: Vec<&str> = old_text.lines().collect();
    let new_lines: Vec<&str> = new_text.lines().collect();
    let prefix = old_lines
        .iter()
        .zip(new_lines.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = old_lines[prefix..]
        .iter()
        .rev()
        .zip(new_lines[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let changed_old = old_lines.len().saturating_sub(prefix + suffix);
    let changed_new = new_lines.len().saturating_sub(prefix + suffix);
    assert!(
        changed_old <= 3 && changed_new <= 4,
        "map TOML diff stays line-local: {changed_old} old / {changed_new} new lines changed"
    );
}

fn upload_root(h: &Harness<App>) -> &Path {
    &h.app().open.as_ref().expect("open").path
}

#[test]
fn m7_b1_pan_zoom_pinch_arrows_and_right_drag_no_menu() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m7-b1-input") else {
        eprintln!("skipping map edit input test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key);
    let viewport = map_doc_at(&h, &doc).viewport;
    let rect = h.widget_rect(viewport).expect("viewport");
    let point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let center = map_doc_at(&h, &doc).center;

    // Right and middle drags pan 1:1 by the dragged pixels.
    for button in [MouseButton::Right, MouseButton::Middle] {
        let camera_before = map_doc_at(&h, &doc).camera;
        let point_before = map_doc_at(&h, &doc).tile_screen_point(center);
        h.pointer_move(point);
        h.mouse_button(button, true);
        h.pointer_move(Point::new(point.x + 40, point.y + 12));
        h.mouse_button(button, false);
        let after = map_doc_at(&h, &doc);
        assert_eq!(
            (
                after.camera.0 - camera_before.0,
                after.camera.1 - camera_before.1
            ),
            (-40.0, -12.0),
            "{button:?} drag pans"
        );
        let point_after = after.tile_screen_point(center);
        assert_eq!(
            (
                point_after.0 - point_before.0,
                point_after.1 - point_before.1
            ),
            (40, 12)
        );
    }
    // Right-drag pan opens no context menu (bevel drag threshold).
    assert!(!h.ui().has_popup(), "right-drag pan leaves no menu open");
    assert!(
        h.menu_items().is_empty(),
        "right-drag pan opens no popup menu"
    );

    // Left drag does not pan.
    let camera_before = map_doc_at(&h, &doc).camera;
    h.pointer_move(point);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(Point::new(point.x + 30, point.y));
    h.mouse_button(MouseButton::Left, false);
    let camera_after = map_doc_at(&h, &doc).camera;
    assert_eq!(camera_after, camera_before, "left drag does not pan");

    // Arrow keys do nothing.
    h.focus_widget(viewport);
    let camera_before = map_doc_at(&h, &doc).camera;
    for key in [
        BevelKey::Left,
        BevelKey::Right,
        BevelKey::Up,
        BevelKey::Down,
    ] {
        h.press_key(key, Modifiers::NONE);
    }
    h.press_key(BevelKey::Down, Modifiers::SHIFT);
    assert_eq!(map_doc_at(&h, &doc).camera, camera_before);

    // Wheel, smooth touchpad scroll and pinch all zoom around the pointer.
    let tile_before = map_doc_at(&h, &doc).tile_at_point((point.x - rect.x, point.y - rect.y));
    let local = (point.x - rect.x, point.y - rect.y);
    h.wheel(point, 1);
    assert_eq!(map_doc_at(&h, &doc).zoom, 200, "wheel zooms");
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before,
        "wheel zooms around the pointer"
    );
    h.wheel_pixels(point, 0.0, 10.0);
    assert_eq!(map_doc_at(&h, &doc).zoom, 100, "smooth scroll zooms out");
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before,
        "smooth scroll zooms around the pointer"
    );
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Started);
    h.pinch(point, 0.2);
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Ended);
    assert_eq!(map_doc_at(&h, &doc).zoom, 200, "pinch zooms in");
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before,
        "pinch zooms around the pointer"
    );
    h.pinch(point, -0.2);
    assert_eq!(map_doc_at(&h, &doc).zoom, 100, "pinch out zooms out");

    // Tool shortcuts reach the focused viewport.
    h.focus_widget(viewport);
    h.press_key(BevelKey::Char('e'), Modifiers::NONE);
    assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Eraser);
    h.press_key(BevelKey::Char('g'), Modifiers::NONE);
    assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Fill);
    h.press_key(BevelKey::Char('i'), Modifiers::NONE);
    assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::EyeDropper);
    h.press_key(BevelKey::Char('b'), Modifiers::NONE);
    assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Brush);
}

#[test]
fn m7_b1_screenshots() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-b1-shots") else {
        eprintln!("skipping map edit screenshots: test data missing");
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let map_key = find_town_map(&project).unwrap_or(base_map);
    let doc = DocKey::Map(map_key.clone());
    m47_v1_open_map(&mut h, &map_key);
    // Use the original map's centre so the scene shows real ground art.
    let center = map_doc_at(&h, &doc).center;
    center_tile(&mut h, &doc, center);
    w2_settle_thumbs(&mut h);
    h.render();

    // 1. Tile palette active (ground layer).
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    w2_settle_thumbs(&mut h);
    h.render();
    save_app_screenshot(&mut h, "m7-b1-tile-palette.png");

    // 2. Spec painting: grid layer with a spec selected and a brush stroke.
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("schema").clone();
    let grid_key = schema.map.as_ref().expect("map").grid_layers[0].key.clone();
    send_layer(&mut h, &doc, LayerId::Grid(grid_key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: grid_key,
            value: 9,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, center);
    click_tile(&mut h, &doc, (center.0 + 1, center.1));
    click_tile(&mut h, &doc, (center.0 - 1, center.1 + 1));
    w2_settle_thumbs(&mut h);
    h.render();
    save_app_screenshot(&mut h, "m7-b1-spec-painting.png");

    // 3. NPC spawn stamp form with a real NPC selected and a stack record.
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn")
        .key
        .clone();
    let npc_key = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .next()
        .cloned()
        .expect("an NPC");
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::AddStampRecord { layer: npc_layer },
    );
    w2_settle_thumbs(&mut h);
    h.render();
    save_app_screenshot(&mut h, "m7-b1-npc-spawn-stamp.png");

    // 4. Brush shape editor with a 5x5 pattern (on the ground tile palette).
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    for (dx, dy) in [(0, -1), (0, 1), (1, 0), (-1, 0)] {
        send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx, dy });
    }
    send_tool(&mut h, &doc, Tool::Brush);
    w2_settle_thumbs(&mut h);
    h.render();
    save_app_screenshot(&mut h, "m7-b1-brush-shape.png");
}

#[test]
fn m7_b1_entity_stamp_fields_and_ref_picker() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m7-b1-stamp") else {
        eprintln!("skipping map edit stamp test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("schema").clone();
    let warp_key = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .key
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(warp_key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: warp_key.clone(),
            path: "to.x".to_owned(),
            value: 7,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: warp_key.clone(),
            path: "level_required".to_owned(),
            value: 5,
        },
    );
    {
        let stamp = map_doc_at(&h, &doc).edit.stamp(&warp_key).expect("stamp");
        let record = stamp.selected_record().expect("record");
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.x"),
            Some(&Value::Int(7))
        );
        assert_eq!(record.get("level_required"), Some(&Value::Int(5)));
    }

    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc layer")
        .key
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefPick {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            table: "npcs".to_owned(),
            filter: None,
        },
    );
    h.render();
    let pick = h.app().ref_ui.picker.pick_list();
    assert!(h.ui()[pick].is_open(), "stamp reference picker opens");
    let entries = h
        .app()
        .ref_ui
        .picker
        .entries()
        .expect("picker entries")
        .to_vec();
    let (index, expected_key) = entries
        .iter()
        .enumerate()
        .find_map(|(index, entry)| entry.key.clone().map(|key| (index, key)))
        .expect("a pickable NPC");
    h.send(Msg::Ref(RefMsg::Picked(index)));
    h.render();
    let stamp = map_doc_at(&h, &doc).edit.stamp(&npc_layer).expect("stamp");
    assert_eq!(
        stamp.selected_record().and_then(|r| r.get("npc")),
        Some(&Value::Ref(RefValue::Key(expected_key)))
    );
}

#[test]
fn m7_int_palette_dense_grid_and_animated_thumbnails() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m7-int-palette") else {
        eprintln!("skipping map palette integration test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("schema").clone();
    let layer_def = schema
        .graphic_layer("ground")
        .expect("ground layer")
        .clone();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (canvas, scroll) = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        assert!(palette.canvas.is_some(), "dense tile grid canvas");
        assert!(palette.scroll.is_some(), "palette scroll box");
        assert!(palette.list.is_none(), "no labelled list view");
        (palette.canvas.unwrap(), palette.scroll.unwrap())
    };
    let total = h.app().palette_dock.as_ref().expect("palette").tile_count();
    let graphics = palette::graphic_palette_graphics(&project, &layer_def);
    assert!(total > 9, "the palette lists every resource: {total}");
    assert_eq!(total, graphics.len());
    let canvas_rect = h.widget_rect(canvas).expect("palette canvas laid out");
    let scroll_rect = h.widget_rect(scroll).expect("palette scroll box laid out");
    assert!(
        canvas_rect.height > scroll_rect.height,
        "grid is taller than the pane and scrolls: {canvas_rect:?} vs {scroll_rect:?}"
    );
    assert!(canvas_rect.width >= 200, "dense grid spans the panel");
    // Selecting a tile updates the highlighted palette entry.
    let selected_graphic = graphics[3];
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: selected_graphic,
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("ground"),
        selected_graphic
    );

    let gfx = layer_def
        .gfx
        .strip_prefix("gfx")
        .and_then(|digits| digits.parse::<u16>().ok())
        .expect("gfx number");
    let source = h.app().bitmaps.as_ref().expect("bitmap source").clone();
    let animated_graphic = graphics
        .iter()
        .copied()
        .find(|graphic| {
            let resource =
                u32::try_from(i64::from(*graphic) + i64::from(layer_def.resource_offset))
                    .unwrap_or(0);
            let bitmap = BitmapRef::new(gfx, resource);
            source.size(bitmap).is_some_and(|(width, height)| {
                width > layer_def.animation_threshold && height == 32
            })
        })
        .expect("an animated ground tile");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: animated_graphic,
        },
    );
    let frames_before = h
        .app()
        .palette_dock
        .as_ref()
        .unwrap()
        .animated_frame_count();
    h.send(Msg::Map(MapMsg::Frame {
        doc: doc.clone(),
        since: Duration::from_millis(700),
    }));
    let _ = h.render();
    let frames_after = h
        .app()
        .palette_dock
        .as_ref()
        .unwrap()
        .animated_frame_count();
    assert!(
        frames_after > frames_before,
        "visible animated tiles get frame thumbnails: {frames_before} -> {frames_after}"
    );
}

#[test]
fn m11_final_layer_list_highlight_tracks_active_layer_and_copy_layer() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m11-final-layers") else {
        eprintln!("skipping m11_final_layer_list_highlight: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let ground_key = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .map(|layer| layer.key.clone())
        .expect("ground layer");
    let grid_key = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .map(|layer| layer.key.clone())
        .expect("grid layer");

    let assert_active = |h: &mut Harness<App>, active: &LayerId| {
        let map = map_doc_at(h, &doc);
        let layers = map.layers_ui.as_ref().expect("layer list");
        assert_eq!(
            layers.active_layer().as_ref(),
            Some(active),
            "compact layer list highlights the active layer"
        );
    };
    assert_active(&mut h, &LayerId::Graphic(ground_key.clone()));

    send_layer(&mut h, &doc, LayerId::Grid(grid_key.clone()));
    assert_active(&mut h, &LayerId::Grid(grid_key.clone()));

    // Clicking a row name makes it active; clicking its checkbox toggles visibility only.
    let ground_index = map_doc_at(&h, &doc)
        .layer_entries
        .iter()
        .position(|entry| entry.id == LayerId::Graphic(ground_key.clone()))
        .expect("ground row");
    click_layer_name(&mut h, &doc, ground_index);
    assert_active(&mut h, &LayerId::Graphic(ground_key.clone()));
    assert!(
        map_doc_at(&h, &doc)
            .layers_ui
            .as_ref()
            .unwrap()
            .row_visible(ground_index)
    );
    click_layer_toggle(&mut h, &doc, ground_index);
    assert!(
        !map_doc_at(&h, &doc)
            .layers_ui
            .as_ref()
            .unwrap()
            .row_visible(ground_index),
        "checkbox hides the layer"
    );
    assert_active(&mut h, &LayerId::Graphic(ground_key.clone()));
    click_layer_toggle(&mut h, &doc, ground_index);

    // Tool changes do not change the active layer highlight.
    send_tool(&mut h, &doc, Tool::Eraser);
    assert_active(&mut h, &LayerId::Graphic(ground_key.clone()));
    send_tool(&mut h, &doc, Tool::Brush);
    assert_active(&mut h, &LayerId::Graphic(ground_key.clone()));

    // Copy <layer> switches the active layer and the list highlight follows it.
    send_layer(&mut h, &doc, LayerId::Grid(grid_key.clone()));
    let map = project_map(&h, &map_key);
    let mut tile = None;
    for y in 0..map_height(&map, &schema) {
        for x in 0..map_width(&map, &schema) {
            if map_model::graphic_cell(&map, &ground_key, x, y).unwrap_or(0) > 0 {
                tile = Some((x, y));
                break;
            }
        }
        if tile.is_some() {
            break;
        }
    }
    let tile = tile.expect("map has visible ground content to copy");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::CopyLayer {
            tile,
            layer: LayerId::Graphic(ground_key.clone()),
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Graphic(ground_key.clone()),
        "Copy layer activates the copied layer"
    );
    assert_active(&mut h, &LayerId::Graphic(ground_key));
}

#[test]
fn fb_mapui_add_second_spawn_and_select_it() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("fb-mapui-spawn-crash") else {
        eprintln!("skipping second spawn regression test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key);
    let schema = {
        let open = h.app().open.as_ref().expect("open");
        open.project.map_schema().expect("schema").clone()
    };
    // The item spawn layer is the stacked layer from the crash report.
    let item_layer = entity_layer_by_role(&schema, "item_spawn")
        .or_else(|| entity_layer_by_role(&schema, "npc_spawn"))
        .expect("a stacked spawn layer")
        .key
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(item_layer.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::AddStampRecord {
            layer: item_layer.clone(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectStamp {
            layer: item_layer.clone(),
            index: 1,
        },
    );
    let stamp = map_doc_at(&h, &doc)
        .edit
        .stamp(&item_layer)
        .expect("stack state");
    assert_eq!(stamp.records.len(), 2, "two spawn entries in the stack");
    assert_eq!(
        stamp.selected, 1,
        "selecting the second entry targets the stack, not another document"
    );
    // Removing the selected entry uses the stack index as well.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::RemoveStampRecord {
            layer: item_layer,
            index: 1,
        },
    );
    let stamp = map_doc_at(&h, &doc)
        .edit
        .stamp(
            &entity_layer_by_role(&schema, "item_spawn")
                .or_else(|| entity_layer_by_role(&schema, "npc_spawn"))
                .expect("layer")
                .key,
        )
        .expect("stack state");
    assert_eq!(stamp.records.len(), 1);
    assert_eq!(stamp.selected, 0);
}

/// Screenshots for the compact map editor redesign (run with `--ignored`).
#[test]
#[ignore = "writes the fb-mapui-* review screenshots to the scratchpad"]
fn fb_mapui_screenshots() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping fb-mapui screenshots: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping fb-mapui screenshots: client test data missing");
        return;
    };
    let temp = TempDir::new("fb-mapui-shots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let schema = project.map_schema().expect("maps schema").clone();
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a map");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let initial_center = map_doc_at(&h, &doc).center;
    center_tile(&mut h, &doc, initial_center);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-mapui-overview.png");

    // Brush shape drop-down opened from the toolbar.
    let shape_button = map_doc_at(&h, &doc)
        .shape_button
        .expect("editable map has brush dropdown");
    h.click_widget(shape_button);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-mapui-brush-dropdown.png");
    // Toggle a cell and use a preset from the popup.
    if let Some(rect) = h.ui().popup_rect(0) {
        let toggled = Point::new(rect.x + 4 + 35 + 20 + 9, rect.y + 4 + 30 + 18 + 8);
        h.click(toggled);
        let _ = h.render();
        let preset = Point::new(rect.x + 4 + 6 + 36 + 18, rect.y + 4 + 4 + 10);
        h.click(preset);
        let _ = h.render();
    }
    assert_eq!(
        map_doc_at(&h, &doc).edit.shape.summary(),
        "2×2",
        "preset click sets the shape"
    );
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();

    // NPC Spawn properties with a real NPC selected and a stack entry.
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .key
        .clone();
    let npc_keys: Vec<Key> = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .filter(|key| key.as_str().to_lowercase().contains("crow"))
        .take(2)
        .cloned()
        .collect();
    let npc_key = npc_keys
        .first()
        .cloned()
        .or_else(|| {
            project
                .tables
                .get("npcs")
                .expect("npcs")
                .keys()
                .next()
                .cloned()
        })
        .expect("an NPC");
    let npc_key2 = npc_keys.get(1).cloned().unwrap_or_else(|| npc_key.clone());
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::AddStampRecord {
            layer: npc_layer.clone(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectStamp {
            layer: npc_layer.clone(),
            index: 1,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key2),
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc)
            .edit
            .stamp(&npc_layer)
            .map(|stamp| stamp.selected),
        Some(1),
        "selecting the second stack entry works"
    );
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-mapui-npc-properties.png");

    // Select tool with an iso selection and right-click menu inside it.
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_tool(&mut h, &doc, Tool::Select);
    let center = map_doc_at(&h, &doc).center;
    let from = (center.0 - 2, center.1 - 2);
    let to = (center.0 + 1, center.1);
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(((from.0 + to.0) / 2, (from.1 + to.1) / 2)),
    }));
    let _ = h.render();
    let points = (
        m47_v1_map_tile_point(&h, &doc, from),
        m47_v1_map_tile_point(&h, &doc, to),
    );
    if let (Some((p1, _)), Some((p2, _))) = points {
        h.pointer_move(p1);
        h.mouse_button(MouseButton::Left, true);
        h.pointer_move(p2);
        h.mouse_button(MouseButton::Left, false);
        let _ = h.render();
        let viewport = map_doc_at(&h, &doc).viewport;
        h.focus_widget(viewport);
        let _ = h.render();
        let inside = m47_v1_map_tile_point(&h, &doc, center)
            .map(|(point, _)| point)
            .unwrap_or(p1);
        h.right_click(inside);
        let _ = h.render();
        save_app_screenshot(&mut h, "fb-mapui-select-menu.png");
        let items: Vec<String> = h
            .menu_items()
            .into_iter()
            .map(|(caption, _)| caption)
            .collect();
        for expected in ["Copy", "Cut", "Paste", "Delete"] {
            assert!(
                items.iter().any(|caption| caption.starts_with(expected)),
                "selection context menu has {expected}: {items:?}"
            );
        }
        m47_v1_close_menus(&mut h);
    }
    let _ = h.render();
}
