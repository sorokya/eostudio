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
    let map_data = project.map_documents.get(&map_key).expect("map data");
    let expected_layers = map_schema.graphic_layers.len()
        + map_schema.grid_layers.len()
        + map_schema
            .entity_layers
            .iter()
            .filter(|layer| {
                layer.role.as_deref() != Some("door_key")
                    || !map_model::entity_layer_records(map_data, &layer.key).is_empty()
            })
            .count();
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
    {
        let palette = h.app().palette_dock.as_ref().unwrap();
        assert!(
            palette.canvas.is_some() && palette.list.is_none(),
            "grid palette uses the dense tile grid"
        );
        assert_eq!(
            palette.tile_count(),
            schema
                .enum_def(&map_schema.grid_layers[0].enum_name)
                .map(|definition| definition.values.len())
                .unwrap_or(0)
        );
    }

    // Switch to an entity layer -> entity properties form is shown.
    let entity_key = map_schema.entity_layers[0].key.clone();
    send_layer(&mut h, &doc, LayerId::Entity(entity_key.clone()));
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Entity(entity_key.clone())
    );
    assert!(h.app().palette_dock.as_ref().unwrap().list.is_some());

    // Visibility checkbox is independent from the active layer; hiding the
    // active layer keeps it drawn until another layer becomes active.
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    let viewport = map_doc_at(&h, &doc).viewport;
    let before = h.ui()[viewport].renderer().scene().sprites.len();
    click_layer_toggle(&mut h, &doc, 0);
    let after_active_hidden = h.ui()[viewport].renderer().scene().sprites.len();
    assert_eq!(
        after_active_hidden, before,
        "the active layer is still drawn while its eye is off"
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Graphic("ground".to_owned())
    );
    let other_graphic = map_schema.graphic_layers[1].key.clone();
    send_layer(&mut h, &doc, LayerId::Graphic(other_graphic));
    let after_other_active = h.ui()[viewport].renderer().scene().sprites.len();
    assert!(
        after_other_active < before,
        "visibility checkbox hides the ground layer once another layer is active: {before} -> {after_other_active}"
    );
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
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

    // Wheel, smooth touchpad scroll and pinch all zoom around the pointer on
    // the fine ladder; fractional touchpad deltas accumulate so a gentle swipe
    // moves exactly one step.
    let tile_before = map_doc_at(&h, &doc).tile_at_point((point.x - rect.x, point.y - rect.y));
    let local = (point.x - rect.x, point.y - rect.y);
    h.wheel(point, 1);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        125,
        "one wheel notch is one step"
    );
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before,
        "wheel zooms around the pointer"
    );
    h.wheel_pixels(point, 0.0, 10.0);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        125,
        "a partial touchpad delta does not zoom yet"
    );
    h.wheel_pixels(point, 0.0, 5.0);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        100,
        "a gentle 15 px touchpad swipe is one step out"
    );
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before,
        "smooth scroll zooms around the pointer"
    );
    h.wheel_pixels(point, 0.0, -7.0);
    assert_eq!(map_doc_at(&h, &doc).zoom, 100, "partial swipe inward waits");
    h.wheel_pixels(point, 0.0, -8.0);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        125,
        "a gentle swipe inward zooms in"
    );
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before,
        "gentle inward swipe zooms around the pointer"
    );
    h.wheel_pixels(point, 0.0, 15.0);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        100,
        "one notch-equivalent back out"
    );
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Started);
    h.pinch(point, 0.2);
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Ended);
    assert_eq!(map_doc_at(&h, &doc).zoom, 125, "pinch zooms in");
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
    assert_eq!(
        total,
        graphics.len() + 1,
        "the palette lists the blank cell first and then every resource"
    );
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
#[ignore = "writes the fb-mapui-* review screenshots to target/review"]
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

    // Brush shape drop-down opened from the main toolbar.
    click_toolbar_button_arrow(&mut h, crate::shell::toolbar::SHAPE);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-mapui-brush-dropdown.png");
    let items: Vec<String> = h.menu_items().into_iter().map(|(c, _)| c).collect();
    for expected in ["1×1", "2×2", "3×3", "5×5", "Custom Shape"] {
        assert!(
            items.iter().any(|caption| caption.starts_with(expected)),
            "brush shape menu has {expected}: {items:?}"
        );
    }
    let preset_index = items
        .iter()
        .position(|caption| caption.starts_with("2×2"))
        .expect("2×2 preset");
    for _ in 0..=preset_index {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.shape.summary(),
        "2×2",
        "preset menu item sets the shape"
    );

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

// ---------------------------------------------------------------------------
// Feedback: map entity data (warp door/key fields, coord picker, chest key,
// static NPC direction, spawn time units, sign text/rendering)
// ---------------------------------------------------------------------------

fn open_town_fixture(label: &str) -> Option<(TempDir, TestHooks, Harness<App>, Key, Project)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&project).expect("a town map");
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    m47_v1_open_map(&mut h, &map_key);
    h.render();
    Some((temp, hooks, h, map_key, project))
}

fn page_edit_texts(h: &mut Harness<App>) -> Vec<String> {
    let mut out = Vec::new();
    for handle in h.widgets::<bevel::Edit<Msg>>() {
        if h.widget_rect(handle).is_some() {
            out.push(h.ui()[handle].text().to_owned());
        }
    }
    out
}

fn page_memo_texts(h: &mut Harness<App>) -> Vec<String> {
    let mut out = Vec::new();
    for handle in h.widgets::<bevel::Memo<Msg>>() {
        if h.widget_rect(handle).is_some() {
            out.push(h.ui()[handle].text().to_owned());
        }
    }
    out
}

fn page_label_texts(h: &mut Harness<App>) -> Vec<String> {
    let mut out = Vec::new();
    for handle in h.widgets::<bevel::Label>() {
        if h.widget_rect(handle).is_some() {
            out.push(h.ui()[handle].caption().to_owned());
        }
    }
    out
}

#[test]
fn fb_mapdata_warp_and_chest_forms() {
    let Some((_temp, _hooks, mut h, map_key, project)) = open_town_fixture("fb-mapdata-warp-chest")
    else {
        eprintln!("skipping fb map data warp/chest test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let schema = project.map_schema().expect("maps schema").clone();

    // ---- Warp form: Door checkbox + Key dropdown (filtered items) ----
    let warp_key = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .key
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(warp_key.clone()));
    let (check, combo, labels, values, pick_button) = {
        let palette_ui = h.app().palette_dock.as_ref().expect("palette");
        (
            palette_ui
                .stamp_checks
                .get("door")
                .copied()
                .expect("door checkbox"),
            palette_ui
                .stamp_lookup_links
                .get("warps|door")
                .copied()
                .expect("door key link"),
            palette_ui
                .stamp_lookup_labels
                .get("door")
                .cloned()
                .expect("door key labels"),
            palette_ui
                .stamp_lookup_values
                .get("door")
                .cloned()
                .expect("door key values"),
            palette_ui
                .stamp_coord_pick
                .expect("warp destination Pick on map button"),
        )
    };
    assert_eq!(labels[0], "(none)", "key dropdown starts with (none)");
    assert_eq!(values[0], None);
    for name in ["Normal Key", "Silver Key", "Crystal Key", "Wraith Key"] {
        assert!(
            labels.iter().any(|label| label == name),
            "key list has {name}: {labels:?}"
        );
    }
    assert!(
        !labels.iter().any(|label| label == "Gold"),
        "key list filters out non-Key items: {labels:?}"
    );
    let wraith = labels
        .iter()
        .position(|label| label == "Wraith Key")
        .expect("Wraith Key row");
    assert_eq!(
        values[wraith],
        Some(4),
        "Wraith Key stores its spec1 key number"
    );
    assert_eq!(h.ui()[check].caption(), "", "door checkbox caption");
    assert!(!h.ui()[check].is_checked(), "new warp is not a door");
    assert_eq!(h.ui()[combo].caption(), "(none)");
    assert_eq!(h.ui()[pick_button].caption(), "Pick on Map\u{2026}");

    // Toggling the checkbox encodes a keyless door (1); choosing a key
    // encodes its key number (>= 2).
    h.click_widget(check);
    let _ = h.render();
    {
        let stamp = map_doc_at(&h, &doc).edit.stamp(&warp_key).expect("stamp");
        assert_eq!(
            stamp.selected_record().and_then(|r| r.get("door")),
            Some(&Value::Int(1))
        );
    }
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampDoorKey {
            layer: warp_key.clone(),
            path: "door".to_owned(),
            key: Some(4),
        },
    );
    {
        let (combo, check) = {
            let palette_ui = h.app().palette_dock.as_ref().expect("palette");
            (
                palette_ui
                    .stamp_lookup_links
                    .get("warps|door")
                    .copied()
                    .expect("door key link"),
                palette_ui
                    .stamp_checks
                    .get("door")
                    .copied()
                    .expect("door check"),
            )
        };
        assert_eq!(h.ui()[combo].caption(), "Wraith Key");
        assert!(h.ui()[check].is_checked());
        let stamp = map_doc_at(&h, &doc).edit.stamp(&warp_key).expect("stamp");
        assert_eq!(
            stamp.selected_record().and_then(|r| r.get("door")),
            Some(&Value::Int(4))
        );
    }

    // Coordinate picker: opening it from the warp form, then clicking a tile
    // fills the destination map, X and Y in one edit.
    let pick_button = {
        let palette_ui = h.app().palette_dock.as_ref().expect("palette");
        palette_ui.stamp_coord_pick.expect("coord button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_some(),
        "warp coordinate picker opens"
    );
    let (picked_map, picked_tile, click_point) = {
        let picker = h.app().coord_picker.as_ref().expect("picker open");
        let picked_map = picker.map_key.clone();
        let tile = picker.map_view.center;
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point(tile);
        (picked_map, tile, Point::new(rect.x + sx, rect.y + sy))
    };
    h.click(click_point);
    let _ = h.render();
    assert!(h.app().coord_picker.is_none(), "click closes the picker");
    {
        let stamp = map_doc_at(&h, &doc).edit.stamp(&warp_key).expect("stamp");
        let record = stamp.selected_record().expect("warp record");
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.map"),
            Some(&Value::Ref(RefValue::Key(picked_map.clone()))),
            "picked destination map"
        );
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.x"),
            Some(&Value::Int(i64::from(picked_tile.0)))
        );
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.y"),
            Some(&Value::Int(i64::from(picked_tile.1)))
        );
    }
    // Restore a readable destination and keyed door for the warp screenshot.
    let destination = project
        .map_documents
        .iter()
        .filter(|(key, _)| **key != map_key)
        .map(|(key, map)| (key, map_model::map_display_name(key, map, &schema)))
        .filter(|(_, name)| !name.trim().is_empty() && !name.starts_with("Unnamed"))
        .min_by_key(|(_, name)| name.len())
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| map_key.clone());
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampCoordSet {
            layer: warp_key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(destination.clone()),
            x: 12,
            y: 8,
        },
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-mapdata-warp-form.png");

    // ---- Chest form: Key dropdown + refill period unit ----
    let item_layer = entity_layer_by_role(&schema, "item_spawn")
        .expect("item spawn layer")
        .key
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(item_layer.clone()));
    let key_labels = {
        let palette_ui = h.app().palette_dock.as_ref().expect("palette");
        palette_ui
            .stamp_lookup_labels
            .get("key")
            .cloned()
            .expect("chest key labels")
    };
    assert_eq!(key_labels[0], "(none)");
    for name in ["Normal Key", "Silver Key", "Crystal Key", "Wraith Key"] {
        assert!(
            key_labels.iter().any(|label| label == name),
            "chest key list has {name}"
        );
    }
    let item_schema = schema.entity_layer(&item_layer).expect("layer");
    let key_field = item_schema
        .fields
        .iter()
        .find(|field| field.name == "key")
        .expect("chest key field");
    assert_eq!(key_field.hints.label.as_deref(), Some("Key"));
    let time_field = item_schema
        .fields
        .iter()
        .find(|field| field.name == "time")
        .expect("chest time field");
    assert_eq!(time_field.hints.unit.as_deref(), Some("periods"));
    let gold_key = Key::new("gold").expect("gold key");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: item_layer.clone(),
            path: "item".to_owned(),
            value: RefValue::Key(gold_key),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampLookup {
            layer: item_layer.clone(),
            path: "key".to_owned(),
            value: Some(1),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: item_layer.clone(),
            path: "time".to_owned(),
            value: 10,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: item_layer.clone(),
            path: "amount".to_owned(),
            value: 1,
        },
    );
    let _ = h.render();
    {
        let time_spin = {
            let palette_ui = h.app().palette_dock.as_ref().expect("palette");
            palette_ui
                .stamp_ints
                .get("time")
                .copied()
                .expect("time spin")
        };
        assert_eq!(
            h.ui()[time_spin].get_value(),
            10,
            "time spin shows edited value"
        );
    }
    let labels = page_label_texts(&mut h);
    assert!(
        labels.iter().any(|label| label == "Key:"),
        "chest form Key label: {labels:?}"
    );
    assert!(
        labels.iter().any(|label| label.contains("periods")),
        "chest form shows the refill period unit: {labels:?}"
    );
    {
        let link = {
            let palette_ui = h.app().palette_dock.as_ref().expect("palette");
            palette_ui
                .stamp_lookup_links
                .get("chests|key")
                .copied()
                .expect("key link")
        };
        assert_eq!(h.ui()[link].caption(), "Normal Key");
    }
    save_app_screenshot(&mut h, "fb-mapdata-chest-form.png");
}

#[test]
fn fb_mapdata_static_npc_direction_render_and_screenshot() {
    let Some((_temp, _hooks, mut h, map_key, project)) = open_town_fixture("fb-mapdata-static")
    else {
        eprintln!("skipping fb map data static NPC test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let schema = project.map_schema().expect("maps schema").clone();
    let map = project.map_documents.get(&map_key).expect("map").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .clone();
    let item_layer = entity_layer_by_role(&schema, "item_spawn").cloned();
    let records = entity_layer_records(&map, &npc_layer.key);
    let item_records = item_layer
        .as_ref()
        .map(|layer| entity_layer_records(&map, &layer.key))
        .unwrap_or(&[]);

    // Find a real static spawn (spawn type 7, direction in the time field)
    // with a non-Down direction so the sprite differs from the old default.
    let mut chosen = None;
    for (index, record) in records.iter().enumerate() {
        let Some(direction) = map_model::entity_direction(&npc_layer, record) else {
            continue;
        };
        let Some(tile) = entity_coord(&npc_layer.fields, record) else {
            continue;
        };
        if direction == 0 {
            continue;
        }
        let Some(reference) = entity_first_ref(&npc_layer, record) else {
            continue;
        };
        let Some(graphic) =
            map_doc::npc_graphic_from_ref(&project, &reference.table, reference.value)
        else {
            continue;
        };
        let position = records
            .iter()
            .enumerate()
            .filter(|(_, other)| entity_coord(&npc_layer.fields, other) == Some(tile))
            .position(|(other_index, _)| other_index == index)
            .unwrap_or(0);
        let spawn_count = records
            .iter()
            .filter(|other| entity_coord(&npc_layer.fields, other) == Some(tile))
            .count();
        let item_count = item_records
            .iter()
            .filter(|other| entity_coord(&item_layer.as_ref().unwrap().fields, other) == Some(tile))
            .count();
        chosen = Some((
            index,
            record,
            tile,
            direction,
            graphic,
            position,
            spawn_count + item_count,
        ));
        break;
    }
    let Some((index, record, tile, direction, graphic, position, total)) = chosen else {
        eprintln!("skipping static NPC direction check: no non-Down static spawn in test data");
        return;
    };
    let _ = index;
    let expected_direction = Direction::from_u8(direction).expect("direction 0..3");
    let source = h.app().bitmaps.as_ref().expect("bitmap source").clone();
    let anchor = eostudio_render::map::tile_to_view((0, 0), tile);
    let expected = eostudio_render::npc_sprites(
        graphic,
        expected_direction,
        eostudio_render::NpcAction::Stand,
        0,
        anchor,
        None,
        &source,
    );
    let down = eostudio_render::npc_sprites(
        graphic,
        Direction::Down,
        eostudio_render::NpcAction::Stand,
        0,
        anchor,
        None,
        &source,
    );
    assert_ne!(
        expected.first().map(|sprite| (sprite.src, sprite.flip_x)),
        down.first().map(|sprite| (sprite.src, sprite.flip_x)),
        "test picks a direction whose sprite differs from Down"
    );

    h.send(Msg::Map(MapMsg::ToggleAnimate {
        doc: doc.clone(),
        animate: false,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    let _ = h.render();
    let viewport = map_doc_at(&h, &doc).viewport;
    let scene = h.ui()[viewport].renderer().scene();
    let expected_frame = expected.first().expect("expected NPC standing frame");
    let want_marker = eostudio_render::map::group_marker_sprite(
        &source,
        expected_frame,
        anchor,
        position,
        total,
        None,
    )
    .expect("expected NPC marker");
    assert!(
        scene.sprites.iter().any(|sprite| {
            sprite.src == want_marker.src
                && sprite.dst == want_marker.dst
                && sprite.flip_x == want_marker.flip_x
                && sprite.blend == want_marker.blend
        }),
        "static NPC at {tile:?} faces {expected_direction:?}; expected marker {want_marker:?}"
    );
    assert!(
        !down.iter().any(|wrong| {
            let Some(wrong_marker) = eostudio_render::map::group_marker_sprite(
                &source, wrong, anchor, position, total, None,
            ) else {
                return false;
            };
            scene.sprites.iter().any(|sprite| {
                sprite.src == wrong_marker.src && sprite.flip_x == wrong_marker.flip_x
            })
        }),
        "static NPC is not drawn facing Down"
    );

    // Preview uses the same facing direction.
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.key.clone()));
    let reference = entity_first_ref(&npc_layer, record).expect("npc ref");
    let npc_key = match reference.value {
        RefValue::Key(key) => key.clone(),
        _ => panic!("npc reference key"),
    };
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampEnum {
            layer: npc_layer.key.clone(),
            path: "spawn_type".to_owned(),
            variant: "static".to_owned(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: npc_layer.key.clone(),
            path: "time".to_owned(),
            value: i64::from(direction),
        },
    );
    let preview_tile = (3, 3);
    let preview = {
        let state = map_doc_at(&h, &doc);
        crate::map_edit::preview::build_preview(
            &project,
            &map,
            &schema,
            &state.edit,
            Some(preview_tile),
            true,
            false,
        )
        .expect("preview")
    };
    assert!(
        preview.entities.iter().any(|entity| {
            entity.kind == eostudio_render::map::PreviewEntityKind::Npc
                && entity.tile == preview_tile
                && entity.direction == expected_direction
        }),
        "preview NPC faces {expected_direction:?}: {:?}",
        preview.entities
    );

    // Screenshot the real town map centred between two static border guards
    // facing Left.
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc.clone(),
        zoom: 100,
    }));
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some((85, 47)),
    }));
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-mapdata-static-npc-directions.png");
}

#[test]
fn fb_mapdata_sign_text_form_list_and_screenshot() {
    let Some((_temp, _hooks, mut h, map_key, project)) = open_town_fixture("fb-mapdata-sign")
    else {
        eprintln!("skipping fb map data sign test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let schema = project.map_schema().expect("maps schema").clone();
    let map = project.map_documents.get(&map_key).expect("map").clone();
    let sign_layer = entity_layer_by_role(&schema, "sign")
        .expect("sign layer")
        .clone();
    let records = entity_layer_records(&map, &sign_layer.key);
    let (tile, record, expected_title, expected_message) = records
        .iter()
        .find_map(|record| {
            let tile = entity_coord(&sign_layer.fields, record)?;
            let text = map_model::sign_text(record);
            if text.raw.is_some() || text.title.is_empty() || text.message.is_empty() {
                return None;
            }
            Some((tile, record, text.title, text.message))
        })
        .expect("a readable real sign");
    assert!(
        !expected_title.contains('\u{fffd}') && !expected_message.contains('\u{fffd}'),
        "decoded sign text is readable: {expected_title:?} / {expected_message:?}"
    );

    // Entity List shows both title and message from the decoded record.
    let rows = crate::map_edit::entity_list::collect_entities(&project, &map, &schema);
    let sign_row = rows
        .iter()
        .find(|row| {
            row.layer_key == sign_layer.key
                && row.coord == Some(tile)
                && row.description.contains(&expected_title)
                && row.description.contains(&expected_message)
        })
        .unwrap_or_else(|| panic!("Entity List has sign title and message at {tile:?}"));
    assert!(
        sign_row.description.starts_with("Sign: "),
        "{}",
        sign_row.description
    );

    // Copying the real sign into the form shows its title and message fields.
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::CopyLayer {
            tile,
            layer: LayerId::Entity(sign_layer.key.clone()),
        },
    );
    let _ = h.render();
    let edits = page_edit_texts(&mut h);
    let memos = page_memo_texts(&mut h);
    assert!(
        edits.iter().any(|text| text == &expected_title),
        "sign form Title edit: {edits:?}"
    );
    assert!(
        memos.iter().any(|text| text == &expected_message),
        "sign form Message memo: {memos:?}"
    );
    let labels = page_label_texts(&mut h);
    assert!(labels.iter().any(|label| label == "Title:"));
    assert!(labels.iter().any(|label| label == "Message:"));
    save_app_screenshot(&mut h, "fb-mapdata-sign-form.png");

    // Editing keeps the title/message split intact.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampSignTitle {
            layer: sign_layer.key.clone(),
            text: "Harbor".to_owned(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampSignMessage {
            layer: sign_layer.key.clone(),
            text: "Welcome to the harbor".to_owned(),
        },
    );
    {
        let stamp = map_doc_at(&h, &doc)
            .edit
            .stamp(&sign_layer.key)
            .expect("sign stamp");
        let text = map_model::sign_text(stamp.selected_record().expect("sign record"));
        assert_eq!(text.title, "Harbor");
        assert_eq!(text.message, "Welcome to the harbor");
    }
    let _ = record;
}

fn palette_scroll_view(h: &Harness<App>, scroll: Handle<ScrollBox>) -> bevel::Rect {
    let rect = h.widget_rect(scroll).expect("palette scroll box visible");
    // ScrollBox border and the vertical scroll bar (shown when the form is
    // taller than the pane) are not part of the client area.
    bevel::Rect::new(rect.x + 2, rect.y + 2, rect.width - 4 - 16, rect.height - 4)
}

fn palette_label(h: &mut Harness<App>, caption: &str) -> Handle<bevel::Label> {
    let panel = h.app().palette_dock.as_ref().expect("palette dock").panel;
    let panel_rect = h.widget_rect(panel).expect("palette panel visible");
    h.widgets::<bevel::Label>()
        .into_iter()
        .find(|label| {
            h.ui()[*label].caption() == caption
                && h.widget_rect(*label).is_some_and(|rect| {
                    rect.x >= panel_rect.x && rect.right() <= panel_rect.right()
                })
        })
        .unwrap_or_else(|| panic!("palette label {caption:?} is present"))
}

fn widget_visible_in(
    h: &Harness<App>,
    widget: Handle<impl bevel::Widget<Msg>>,
    view: bevel::Rect,
) -> bool {
    h.widget_rect(widget).is_some_and(|rect| {
        rect.x >= view.x
            && rect.right() <= view.right()
            && rect.y >= view.y
            && rect.bottom() <= view.bottom()
    })
}

fn reveal_palette_widget<W: bevel::Widget<Msg>>(
    h: &mut Harness<App>,
    scroll: Handle<ScrollBox>,
    widget: Handle<W>,
    what: &str,
) {
    let view = palette_scroll_view(h, scroll);
    if widget_visible_in(h, widget, view) {
        return;
    }
    let rect = h
        .widget_rect(widget)
        .unwrap_or_else(|| panic!("{what}: widget has a rect"));
    let current = h.ui()[scroll].position().y;
    let delta = if rect.y < view.y {
        rect.y - view.y
    } else if rect.bottom() > view.bottom() {
        rect.bottom() - view.bottom()
    } else {
        0
    };
    h.ui()[scroll].scroll_to(Point::new(0, (current + delta).max(0)));
    let _ = h.render();
    let view = palette_scroll_view(h, scroll);
    let rect = h
        .widget_rect(widget)
        .unwrap_or_else(|| panic!("{what}: widget has a rect after scrolling"));
    assert!(
        widget_visible_in(h, widget, view),
        "{what} should be fully visible after scrolling: rect={rect:?}, view={view:?}"
    );
}

fn reveal_palette_label(h: &mut Harness<App>, scroll: Handle<ScrollBox>, caption: &str) {
    let label = palette_label(h, caption);
    reveal_palette_widget(h, scroll, label, &format!("label {caption:?}"));
}

fn scroll_to_top(h: &mut Harness<App>, scroll: Handle<ScrollBox>) {
    h.ui()[scroll].scroll_to(Point::new(0, 0));
    let _ = h.render();
}

fn scroll_to_bottom(h: &mut Harness<App>, scroll: Handle<ScrollBox>) -> i32 {
    h.ui()[scroll].scroll_to(Point::new(0, 100_000));
    let _ = h.render();
    h.ui()[scroll].position().y
}

#[test]
fn fb_props_entity_forms_scroll_and_screenshots() {
    let Some((_temp, _hooks, mut h, map_key, project)) = open_town_fixture("fb-props-forms") else {
        eprintln!("skipping fb props forms test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_key = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .key
        .clone();
    let item_key = entity_layer_by_role(&schema, "item_spawn")
        .expect("item spawn layer")
        .key
        .clone();
    let spawn_key = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .key
        .clone();

    // ---- Warp form screenshot at the default split ----
    send_layer(&mut h, &doc, LayerId::Entity(warp_key.clone()));
    let destination = project
        .map_documents
        .iter()
        .filter(|(key, _)| **key != map_key)
        .map(|(key, map)| (key, map_model::map_display_name(key, map, &schema)))
        .filter(|(_, name)| !name.trim().is_empty() && !name.starts_with("Unnamed"))
        .min_by_key(|(_, name)| name.len())
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| map_key.clone());
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampCoordSet {
            layer: warp_key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(destination),
            x: 12,
            y: 8,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampDoorKey {
            layer: warp_key.clone(),
            path: "door".to_owned(),
            key: Some(4),
        },
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-props-warp.png");

    // ---- Chest form screenshot at the default split ----
    send_layer(&mut h, &doc, LayerId::Entity(item_key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: item_key.clone(),
            path: "item".to_owned(),
            value: RefValue::Key(Key::new("gold").expect("gold key")),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampLookup {
            layer: item_key.clone(),
            path: "key".to_owned(),
            value: Some(1),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: item_key.clone(),
            path: "time".to_owned(),
            value: 10,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: item_key.clone(),
            path: "amount".to_owned(),
            value: 1,
        },
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-props-chest.png");

    // ---- NPC form screenshot at the default split ----
    send_layer(&mut h, &doc, LayerId::Entity(spawn_key.clone()));
    let npc_key = project
        .map_documents
        .get(&map_key)
        .and_then(|map| {
            entity_layer_records(map, &spawn_key)
                .iter()
                .find_map(|record| match record.get("npc") {
                    Some(Value::Ref(RefValue::Key(key))) => Some(key.clone()),
                    _ => None,
                })
        })
        .or_else(|| {
            project
                .tables
                .get("npcs")
                .and_then(|table| table.keys().next().cloned())
        })
        .expect("an NPC for the spawn form");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: spawn_key.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: spawn_key.clone(),
            path: "time".to_owned(),
            value: 30,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: spawn_key.clone(),
            path: "amount".to_owned(),
            value: 2,
        },
    );
    let _ = h.render();
    save_app_screenshot(&mut h, "fb-props-npc.png");

    // Shrink the window so the Palette / Properties tab is short enough that
    // the warp and chest forms no longer fit; every field must be reachable by
    // scrolling.
    let main_form = h.app().form;
    h.ui().set_form_size(main_form, 1100, 300);
    let _ = h.render();
    let _ = h.render();

    // Warp form: all fields reachable after scrolling.
    send_layer(&mut h, &doc, LayerId::Entity(warp_key.clone()));
    let (scroll, ints, lookup_links, checks, links, coord_pick) = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        (
            palette.scroll.expect("entity form scroll box"),
            palette.stamp_ints.clone(),
            palette.stamp_lookup_links.clone(),
            palette.stamp_checks.clone(),
            palette.ref_links.clone(),
            palette.stamp_coord_pick.expect("warp coord pick button"),
        )
    };
    assert!(
        scroll_to_bottom(&mut h, scroll) > 0,
        "the warp form is taller than the shrunken pane"
    );
    scroll_to_top(&mut h, scroll);
    reveal_palette_label(&mut h, scroll, "Destination Map:");
    reveal_palette_widget(
        &mut h,
        scroll,
        links["warps|to.map"],
        "warp Destination Map",
    );
    reveal_palette_widget(&mut h, scroll, coord_pick, "warp Pick on map");
    reveal_palette_label(&mut h, scroll, "Destination X:");
    reveal_palette_widget(&mut h, scroll, ints["to.x"], "warp Destination X");
    reveal_palette_label(&mut h, scroll, "Destination Y:");
    reveal_palette_widget(&mut h, scroll, ints["to.y"], "warp Destination Y");
    reveal_palette_label(&mut h, scroll, "Level required:");
    reveal_palette_widget(
        &mut h,
        scroll,
        ints["level_required"],
        "warp Level required",
    );
    reveal_palette_label(&mut h, scroll, "Door:");
    reveal_palette_widget(&mut h, scroll, checks["door"], "warp Door");
    reveal_palette_label(&mut h, scroll, "Key:");
    reveal_palette_widget(&mut h, scroll, lookup_links["warps|door"], "warp Key");

    // Chest form: all fields reachable after scrolling.
    send_layer(&mut h, &doc, LayerId::Entity(item_key.clone()));
    let (scroll, ints, lookup_links, links) = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        (
            palette.scroll.expect("entity form scroll box"),
            palette.stamp_ints.clone(),
            palette.stamp_lookup_links.clone(),
            palette.ref_links.clone(),
        )
    };
    let chest_max = scroll_to_bottom(&mut h, scroll);
    assert!(
        chest_max > 0,
        "the chest form is taller than the shrunken pane"
    );
    // Scrolled to the bottom, the last fields are visible; then reset for the
    // full top-to-bottom reachability sweep.
    scroll_to_top(&mut h, scroll);
    reveal_palette_label(&mut h, scroll, "Key:");
    reveal_palette_widget(&mut h, scroll, lookup_links["chests|key"], "chest Key");
    reveal_palette_label(&mut h, scroll, "Slot 1");
    reveal_palette_label(&mut h, scroll, "Item:");
    reveal_palette_widget(&mut h, scroll, links["chests|item"], "chest Item");
    reveal_palette_label(&mut h, scroll, "Refill time:");
    reveal_palette_widget(&mut h, scroll, ints["time"], "chest Refill time");
    reveal_palette_label(&mut h, scroll, "periods");
    reveal_palette_label(&mut h, scroll, "Amount:");
    reveal_palette_widget(&mut h, scroll, ints["amount"], "chest Amount");

    // Loading a new entity layer while the current form is scrolled down
    // starts at the first field rather than keeping the stale scroll offset.
    h.ui()[scroll].scroll_to(Point::new(0, chest_max));
    let _ = h.render();
    assert!(h.ui()[scroll].position().y > 0);
    send_layer(&mut h, &doc, LayerId::Entity(warp_key.clone()));
    let (scroll, links) = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        (
            palette.scroll.expect("entity form scroll box"),
            palette.ref_links.clone(),
        )
    };
    assert_eq!(
        h.ui()[scroll].position().y,
        0,
        "activating an entity layer starts its form at the first field"
    );
    let view = palette_scroll_view(&h, scroll);
    let first = h
        .widget_rect(links["warps|to.map"])
        .expect("first warp field visible");
    assert!(
        first.y >= view.y
            && first.bottom() <= view.bottom()
            && first.x >= view.x
            && first.right() <= view.right(),
        "first field is visible when the entity layer becomes active: {first:?} in {view:?}"
    );
}

fn fb2_tree_node_point(
    h: &mut Harness<App>,
    tree: Handle<bevel::TreeView<Msg>>,
    target: bevel::NodeId,
) -> Option<Point> {
    let rect = h.widget_rect(tree)?;
    let font = h.ui().font().cloned();
    let metrics = h.ui().theme_metrics();
    for y in (0..rect.height).step_by(2) {
        for x in (40..rect.width.saturating_sub(4)).step_by(4) {
            if h.ui()[tree].hit_test(Point::new(x, y), font.as_ref(), &metrics) == Some(target) {
                return Some(Point::new(rect.x + x, rect.y + y));
            }
        }
    }
    None
}

fn fb2_click_dock_tab(h: &mut Harness<App>, panel_id: &str) {
    let dock = h.app().dock;
    let dock_rect = h.widget_rect(dock).expect("dock host visible");
    let tab = h.ui()[dock]
        .tab_rect(panel_id)
        .unwrap_or_else(|| panic!("dock tab {panel_id} visible"));
    h.click(Point::new(
        dock_rect.x + tab.x + tab.width / 2,
        dock_rect.y + tab.y + tab.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].is_panel_active(panel_id),
        Some(true),
        "clicking a dock tab activates {panel_id}"
    );
}

fn fb2_palette_help(h: &mut Harness<App>) -> (String, String) {
    let (title_handle, body_handle) = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        (palette.help_title, palette.help_body)
    };
    let title = title_handle
        .map(|handle| h.ui()[handle].caption().to_owned())
        .unwrap_or_default();
    let body = body_handle
        .map(|handle| h.ui()[handle].caption().to_owned())
        .unwrap_or_default();
    (title, body)
}

#[test]
fn fb2_forms_chest_npc_warp_help_icons_entity_list_and_roundtrip() {
    let Some((_temp, _hooks, mut h, town_key, project)) = open_town_fixture("fb2-forms") else {
        eprintln!("skipping fb2 forms test: test data missing");
        return;
    };
    let schema = project.map_schema().expect("maps schema").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .clone();
    let item_layer = entity_layer_by_role(&schema, "item_spawn")
        .expect("item spawn layer")
        .clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();

    // ---- Chest form: one key across every slot record, slots/limit/RNG text ----
    if let Some(chest_key) = project.map_documents.iter().find_map(|(key, map)| {
        map.entity_layers
            .get(&item_layer.key)
            .is_some_and(|records| !records.is_empty())
            .then(|| key.clone())
    }) {
        let chest_doc = DocKey::Map(chest_key.clone());
        let _ = m47_v1_open_map(&mut h, &chest_key);
        let _ = h.render();
        let source_map = project
            .map_documents
            .get(&chest_key)
            .expect("chest map")
            .clone();
        let tile = entity_layer_records(&source_map, &item_layer.key)
            .iter()
            .find_map(|record| entity_coord(&item_layer.fields, record))
            .expect("a chest tile");
        send_layer(&mut h, &chest_doc, LayerId::Entity(item_layer.key.clone()));
        send_edit(
            &mut h,
            &chest_doc,
            MapEditMsg::CopyLayer {
                tile,
                layer: LayerId::Entity(item_layer.key.clone()),
            },
        );
        let slot_field = item_layer
            .fields
            .iter()
            .find(|field| {
                field
                    .presentation_for(&Record::new())
                    .widget
                    .as_deref()
                    .is_some_and(|widget| widget == "slot" || widget.starts_with("slot:"))
            })
            .cloned()
            .expect("schema slot hint");
        let has_slot_one = map_doc_at(&h, &chest_doc)
            .edit
            .stamp(&item_layer.key)
            .is_some_and(|stamp| {
                stamp.records.iter().any(|record| {
                    record.get(&slot_field.name).and_then(map_model::value_i32) == Some(1)
                })
            });
        if !has_slot_one {
            send_edit(
                &mut h,
                &chest_doc,
                MapEditMsg::AddStampCandidate {
                    layer: item_layer.key.clone(),
                    path: slot_field.name.clone(),
                    value: 1,
                },
            );
        }
        // Add an alternative candidate in the first slot so the grouped random
        // refill is visible in the form.
        send_edit(
            &mut h,
            &chest_doc,
            MapEditMsg::AddStampCandidate {
                layer: item_layer.key.clone(),
                path: slot_field.name.clone(),
                value: 0,
            },
        );
        let _ = h.render();
        let before = map_doc_at(&h, &chest_doc)
            .edit
            .stamp(&item_layer.key)
            .expect("chest stamp")
            .records
            .clone();
        assert!(before.len() >= 3, "chest has two slots and an alternative");
        assert_eq!(
            before.last().and_then(|record| record.get("amount")),
            Some(&Value::Int(1)),
            "a new empty candidate starts with amount 1"
        );
        {
            let links: Vec<_> = {
                let palette = h.app().palette_dock.as_ref().expect("palette dock");
                palette
                    .ref_links
                    .iter()
                    .filter(|(key, _)| key.starts_with(&format!("{}|item", item_layer.key)))
                    .map(|(_, link)| *link)
                    .collect()
            };
            let item_links: Vec<String> = links
                .into_iter()
                .map(|link| h.ui()[link].caption().to_owned())
                .collect();
            assert!(
                item_links
                    .iter()
                    .any(|caption| caption == "Choose item\u{2026}"),
                "an empty chest candidate offers a picker instead of (none): {item_links:?}"
            );
            assert!(
                !item_links.iter().any(|caption| caption == "(none)"),
                "empty chest candidates never show the (none) item: {item_links:?}"
            );
        }
        let first_record = before.first().expect("first chest record").clone();
        let key_field = item_layer
            .fields
            .iter()
            .find(|field| field.presentation_for(&first_record).lookup.is_some())
            .cloned()
            .expect("key field with schema lookup");
        let key_lookup = key_field
            .presentation_for(&first_record)
            .lookup
            .clone()
            .expect("key lookup");
        send_edit(
            &mut h,
            &chest_doc,
            MapEditMsg::StampLookupPick {
                layer: item_layer.key.clone(),
                path: key_field.name.clone(),
                lookup: key_lookup,
            },
        );
        let _ = h.render();
        let entries = h
            .app()
            .ref_ui
            .picker
            .entries()
            .expect("chest key picker entries")
            .to_vec();
        let (pick_index, pick) = entries
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, entry)| entry.value == Some(1))
            .or_else(|| entries.iter().enumerate().nth(1))
            .expect("a key item row");
        assert!(
            pick.icon_key.is_some(),
            "key picker rows resolve the item's real icon: {pick:?}"
        );
        let picked_value = pick.value.expect("key lookup value");
        let picked_label = pick.label.clone();
        let picked_key = pick.key.clone().expect("key item key");
        h.send(Msg::Ref(RefMsg::Picked(pick_index)));
        let _ = h.render();
        let pick_handle = h.app().ref_ui.picker.pick_list();
        h.ui().close_pick_list(pick_handle);
        let _ = h.render();
        let after = map_doc_at(&h, &chest_doc)
            .edit
            .stamp(&item_layer.key)
            .expect("chest stamp")
            .records
            .clone();
        assert_eq!(after.len(), before.len(), "chest key keeps every record");
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(
                new.get(&key_field.name),
                Some(&Value::Int(picked_value)),
                "the chest key applies to every slot record"
            );
            for (name, old_value) in old.iter() {
                if name == &key_field.name {
                    continue;
                }
                assert_eq!(
                    new.get(name),
                    Some(old_value),
                    "editing the chest key preserves every other record value"
                );
            }
        }
        let (key_link, has_key_icon) = {
            let palette = h.app().palette_dock.as_ref().expect("palette dock");
            let key_link = palette
                .stamp_lookup_links
                .get(&format!("{}|{}", item_layer.key, key_field.name))
                .copied()
                .expect("chest key link");
            let key_item = project
                .tables
                .get("items")
                .and_then(|records| records.get(&picked_key))
                .expect("picked key item record");
            let key_icon = record_icon(&project, "items", key_item).expect("key item icon");
            (key_link, palette.icon_links.contains_key(&key_icon))
        };
        assert_eq!(h.ui()[key_link].caption(), picked_label);
        assert!(
            has_key_icon,
            "chest key link is bound to the key item's real icon"
        );
        let item_field = item_layer
            .fields
            .iter()
            .find(|field| field.reference.is_some() && matches!(field.ty, FieldType::Int { .. }))
            .expect("item ref field");
        if let Some(Value::Ref(RefValue::Key(item_key))) = after[0].get(&item_field.name) {
            let item_record = project
                .tables
                .get("items")
                .and_then(|records| records.get(item_key))
                .expect("item record");
            let item_icon = record_icon(&project, "items", item_record).expect("item icon");
            let palette = h.app().palette_dock.as_ref().expect("palette dock");
            assert!(
                palette.icon_links.contains_key(&item_icon),
                "chest item link is bound to the item's real inventory icon"
            );
        }
        let labels = page_label_texts(&mut h);
        for expected in [
            "Slots",
            "max 5 slots",
            "Item:",
            "Amount:",
            "Refill time:",
            "periods",
            "0\u{2013}64,008",
        ] {
            assert!(
                labels.iter().any(|label| label == expected),
                "chest form shows {expected}: {labels:?}"
            );
        }
        assert!(
            !labels
                .iter()
                .any(|label| label.contains("64008") || label.contains("16.2M")),
            "chest form has no range-label clutter: {labels:?}"
        );
        assert!(
            !labels.iter().any(|label| label == "(none)"),
            "chest form never shows a (none) item label: {labels:?}"
        );
        assert!(
            labels.iter().any(|label| label.contains("Slot 1")),
            "chest form groups by slot: {labels:?}"
        );
        assert!(
            labels
                .iter()
                .any(|label| label.contains("picks one of its items at random")),
            "chest form explains the random refill pick: {labels:?}"
        );
        let (_, help_body) = fb2_palette_help(&mut h);
        assert!(
            help_body.to_lowercase().contains("random"),
            "chest help strip explains the refill: {help_body}"
        );
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let key_icon = record_icon(
            &project,
            "items",
            project
                .tables
                .get("items")
                .and_then(|records| records.get(&picked_key))
                .expect("picked key item record"),
        )
        .expect("key item icon");
        let resolved = h
            .app()
            .ref_ui
            .service
            .as_ref()
            .is_some_and(|cache| cache.get(&key_icon).is_some());
        assert!(resolved, "key icon resolved");
        let has_link = h.app().palette_dock.as_ref().is_some_and(|palette| {
            palette
                .stamp_lookup_links
                .contains_key(&format!("{}|{}", item_layer.key, key_field.name))
        });
        assert!(has_link);
        save_app_screenshot(&mut h, "fb2-int-chest.png");
        // The chest key link opens the picked key item's editor.
        h.click_widget(key_link);
        let _ = h.render();
        let key_item_doc = DocKey::Record {
            table: "items".to_owned(),
            key: picked_key.clone(),
        };
        assert!(
            h.app()
                .documents
                .iter()
                .any(|document| document.key == key_item_doc && document.open),
            "the chest key link opens the item editor"
        );
    }

    // Back to the town map for NPC/warp/Entity List checks.
    let town_doc = m47_v1_open_map(&mut h, &town_key);
    let _ = h.render();

    // ---- NPC spawn form: real standing-frame icon, labels, ranges, help strip ----
    send_layer(&mut h, &town_doc, LayerId::Entity(npc_layer.key.clone()));
    let npc_key = project
        .tables
        .get("npcs")
        .and_then(|records| {
            records.iter().find_map(|(key, record)| {
                record_icon(&project, "npcs", record).map(|_| key.clone())
            })
        })
        .expect("an NPC with a standing-frame icon");
    for _ in 0..1 {
        send_edit(
            &mut h,
            &town_doc,
            MapEditMsg::StampRefSet {
                layer: npc_layer.key.clone(),
                path: "npc".to_owned(),
                value: RefValue::Key(npc_key.clone()),
            },
        );
    }
    send_edit(
        &mut h,
        &town_doc,
        MapEditMsg::AddStampRecord {
            layer: npc_layer.key.clone(),
        },
    );
    send_edit(
        &mut h,
        &town_doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key.clone()),
        },
    );
    let _ = h.render();
    let npc_record = project
        .tables
        .get("npcs")
        .and_then(|records| records.get(&npc_key))
        .expect("npc record");
    let npc_icon = record_icon(&project, "npcs", npc_record).expect("npc standing icon");
    {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        assert!(
            palette.icon_links.contains_key(&npc_icon),
            "NPC reference link uses the NPC's standing-frame icon"
        );
    }
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        assert!(
            palette.thumb_indices.contains_key(&npc_icon),
            "stack list resolves the NPC's real icon"
        );
    }
    let labels = page_label_texts(&mut h);
    for expected in [
        "NPC:",
        "Behaviour:",
        "Respawn:",
        "Amount:",
        "0\u{2013}64,008",
        "0\u{2013}252",
    ] {
        assert!(
            labels.iter().any(|label| label == expected),
            "NPC form shows {expected}: {labels:?}"
        );
    }

    // Help strip follows focus and uses the shortened field help.
    let respawn_spin = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        palette
            .stamp_ints
            .get("time")
            .copied()
            .expect("respawn spin")
    };
    h.focus_widget(respawn_spin);
    let _ = h.render();
    let (title, body) = fb2_palette_help(&mut h);
    assert_eq!(title, "Respawn", "focused field title in help strip");
    assert!(
        body.contains("Respawn time in seconds") && body.contains("EOSERV"),
        "respawn help is a plain sentence with the server difference: {body}"
    );
    let behaviour_combo = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        palette
            .stamp_combos
            .get("spawn_type")
            .copied()
            .expect("behaviour combo")
    };
    h.focus_widget(behaviour_combo);
    let _ = h.render();
    let (title, body) = fb2_palette_help(&mut h);
    assert_eq!(title, "Behaviour", "help strip updates on focus");
    assert!(body.contains("Static"), "behaviour help: {body}");

    // Clicking a stack entry selects it and the highlight stays visible even
    // after focus returns to a form field.
    let (list, list_rect) = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        let list = palette.list.expect("NPC stack list");
        (list, h.widget_rect(list).expect("stack list visible"))
    };
    h.click(Point::new(list_rect.x + 40, list_rect.y + 26));
    let _ = h.render();
    assert_eq!(
        ui_selected_row(&mut h, list),
        Some(1),
        "clicking a stack entry selects it"
    );
    assert_eq!(
        map_doc_at(&h, &town_doc)
            .edit
            .stamp(&npc_layer.key)
            .unwrap()
            .selected,
        1
    );
    assert!(h.ui()[list].is_row_select());
    h.focus_widget(respawn_spin);
    let _ = h.render();
    assert_eq!(ui_selected_row(&mut h, list), Some(1));
    save_app_screenshot(&mut h, "fb2-int-npc.png");

    // Clicking between NPC/Item Spawns keeps the active-layer and stack-list
    // selection highlight visible.
    let entries = map_doc_at(&h, &town_doc).layer_entries.clone();
    let npc_index = entries
        .iter()
        .position(|entry| entry.id == LayerId::Entity(npc_layer.key.clone()))
        .expect("NPC layer row");
    let item_index = entries
        .iter()
        .position(|entry| entry.id == LayerId::Entity(item_layer.key.clone()))
        .expect("Item Spawns layer row");
    click_layer_name(&mut h, &town_doc, item_index);
    assert_eq!(
        map_doc_at(&h, &town_doc).edit.active_layer,
        LayerId::Entity(item_layer.key.clone())
    );
    assert_eq!(
        map_doc_at(&h, &town_doc)
            .layers_ui
            .as_ref()
            .unwrap()
            .active_layer(),
        Some(LayerId::Entity(item_layer.key.clone()))
    );
    click_layer_name(&mut h, &town_doc, npc_index);
    assert_eq!(
        map_doc_at(&h, &town_doc).edit.active_layer,
        LayerId::Entity(npc_layer.key.clone())
    );
    assert_eq!(
        map_doc_at(&h, &town_doc)
            .layers_ui
            .as_ref()
            .unwrap()
            .active_layer(),
        Some(LayerId::Entity(npc_layer.key.clone()))
    );
    {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        let list = palette.list.expect("NPC stack list rebuilt");
        assert!(h.ui()[list].is_row_select());
        assert_eq!(ui_selected_row(&mut h, list), Some(1));
    }

    // ---- Warp form: destination picker, range labels, key picker with icon ----
    send_layer(&mut h, &town_doc, LayerId::Entity(warp_layer.key.clone()));
    let destination = project
        .map_documents
        .iter()
        .filter(|(key, _)| **key != town_key)
        .map(|(key, map)| (key, map_model::map_display_name(key, map, &schema)))
        .filter(|(_, name)| !name.trim().is_empty() && !name.starts_with("Unnamed"))
        .min_by_key(|(_, name)| name.len())
        .map(|(key, _)| key.clone())
        .unwrap_or_else(|| town_key.clone());
    send_edit(
        &mut h,
        &town_doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(destination.clone()),
            x: 12,
            y: 8,
        },
    );
    send_edit(
        &mut h,
        &town_doc,
        MapEditMsg::StampDoorKey {
            layer: warp_layer.key.clone(),
            path: "door".to_owned(),
            key: Some(4),
        },
    );
    let _ = h.render();
    let wraith_key = project
        .map_schema()
        .and_then(|_| {
            let door_field = warp_layer
                .fields
                .iter()
                .find(|field| field.hints.widget.as_deref() == Some("door"))?;
            let lookup = door_field.presentation_for(&Record::new()).lookup?;
            eostudio_core::map_model::lookup_entries(&project, &lookup)
                .into_iter()
                .find(|entry| entry.value == 4)
                .map(|entry| entry.key)
        })
        .expect("Wraith Key lookup entry");
    let wraith_record = project
        .tables
        .get("items")
        .and_then(|records| records.get(&wraith_key))
        .expect("Wraith Key record");
    let wraith_icon = record_icon(&project, "items", wraith_record).expect("Wraith Key icon");
    let (warp_key_link, has_wraith_icon) = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        let link = palette
            .stamp_lookup_links
            .get(&format!("{}|door", warp_layer.key))
            .copied()
            .expect("warp door key link");
        (link, palette.icon_links.contains_key(&wraith_icon))
    };
    assert_eq!(h.ui()[warp_key_link].caption(), "Wraith Key");
    assert!(has_wraith_icon, "warp key picker shows the item icon");
    let labels = page_label_texts(&mut h);
    for expected in [
        "Destination X:",
        "Destination Y:",
        "Level required:",
        "Door:",
        "Key:",
    ] {
        assert!(
            labels.iter().any(|label| label == expected),
            "warp form shows {expected}: {labels:?}"
        );
    }
    let dest_map = project
        .map_documents
        .get(&destination)
        .expect("destination map");
    let dest_w = map_model::map_width(dest_map, &schema);
    let dest_h = map_model::map_height(dest_map, &schema);
    let expected_x = format!("0\u{2013}{dest_w}");
    let expected_y = format!("0\u{2013}{dest_h}");
    assert!(
        labels.iter().any(|label| label == &expected_x)
            && labels.iter().any(|label| label == &expected_y),
        "warp destination fields show the chosen map's bounds {expected_x}/{expected_y}: {labels:?}"
    );
    assert!(
        labels.iter().any(|label| label == "0\u{2013}252"),
        "non-coordinate warp fields keep their schema range: {labels:?}"
    );
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb2-int-warp.png");

    // ---- Entity List: real icons, selection preserved across a refresh ----
    let entity_rows = crate::map_edit::entity_list::collect_entities(
        &project,
        project.map_documents.get(&town_key).expect("town map"),
        &schema,
    );
    let row_with_icon = entity_rows
        .iter()
        .find(|row| row.icon_key.is_some() && row.coord.is_some())
        .or_else(|| {
            entity_rows
                .iter()
                .find(|row| row.members.iter().any(|member| member.icon_key.is_some()))
        })
        .cloned()
        .expect("an entity row with a real icon key");
    let row_icon = row_with_icon
        .icon_key
        .clone()
        .or_else(|| {
            row_with_icon
                .members
                .iter()
                .find_map(|member| member.icon_key.clone())
        })
        .expect("row icon key");
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (tree, host) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.tree, h.app().dock)
    };
    // Switch to the Entity List tab through the dock UI, as a user would after
    // the warp layer change activated the palette tab.
    fb2_click_dock_tab(&mut h, crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID);
    {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        assert!(
            dock.thumb_indices.contains_key(&row_icon),
            "Entity List loaded the real record icon"
        );
        let node = h.ui()[tree]
            .find(&row_with_icon.key)
            .expect("entity row node");
        assert!(
            h.ui()[tree].node_image(node).is_some(),
            "entity row shows an icon"
        );
    }
    if let Some(node) = h.ui()[tree].find(&row_with_icon.key)
        && let Some(point) = fb2_tree_node_point(&mut h, tree, node)
    {
        h.click(point);
        let _ = h.render();
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        assert_eq!(
            dock.selected_key.as_deref(),
            Some(row_with_icon.key.as_str()),
            "clicking an Entity List row records its selection"
        );
        assert_eq!(
            h.ui()[host].is_panel_active(crate::map_edit::palette::PALETTE_PANEL_ID),
            Some(true),
            "selecting an Entity List row opens its form in the Palette dock"
        );
    }
    if let Some(stack_row) = entity_rows.iter().find(|row| !row.members.is_empty()) {
        let node = h.ui()[tree]
            .find(&stack_row.key)
            .expect("stack parent node");
        if let Some(point) = fb2_tree_node_point(&mut h, tree, node) {
            h.click(point);
            let _ = h.render();
            h.send(Msg::Map(MapMsg::EntityExpand {
                doc: town_doc.clone(),
                node,
            }));
            let _ = h.render();
            let refreshed = h.ui()[tree]
                .find(&stack_row.key)
                .expect("stack row still listed");
            assert_eq!(
                h.ui()[tree].selection(),
                Some(refreshed),
                "Entity List keeps the selected row highlighted after refresh"
            );
            assert_eq!(
                h.app()
                    .entity_list_dock
                    .as_ref()
                    .unwrap()
                    .selected_key
                    .as_deref(),
                Some(stack_row.key.as_str())
            );
        }
    }
    let _ = h.render();
    assert_eq!(
        h.ui()[host].is_panel_active(crate::map_edit::palette::PALETTE_PANEL_ID),
        Some(true),
        "selecting an Entity List row shows its editing form in the palette tab"
    );
    fb2_click_dock_tab(&mut h, crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb2-int-entity-list.png");

    // The forms live in the palette tab, so bring that tab to the front through
    // the dock UI before clicking a form's open-referenced-record link.
    fb2_click_dock_tab(&mut h, crate::map_edit::palette::PALETTE_PANEL_ID);
    let _ = h.render();

    // Key/reference links open the referenced record's editor.
    let wraith_doc = DocKey::Record {
        table: "items".to_owned(),
        key: wraith_key.clone(),
    };
    if let Some(link) = h
        .app()
        .palette_dock
        .as_ref()
        .and_then(|palette| {
            palette
                .stamp_lookup_links
                .get(&format!("{}|door", warp_layer.key))
        })
        .copied()
    {
        h.click_widget(link);
        let _ = h.render();
        assert!(
            h.app()
                .documents
                .iter()
                .any(|document| document.key == wraith_doc && document.open),
            "clicking the key picker link opens the item editor"
        );
    }

    // ---- EMF round trip with real chest records stays byte-identical ----
    if let Some(server) = eostudio_testdata::server() {
        let path = server.join("maps/00076.emf");
        if path.is_file() {
            let bytes = fs::read(&path).expect("read chest map");
            let maps_schema =
                eostudio_core::schema::presets::load_table("0.3.x", "maps").expect("maps schema");
            let decoded = eostudio_formats::emf::decode_map(
                &maps_schema,
                eostudio_formats::emf::EMF_LAYOUT,
                "00076.emf",
                &bytes,
            )
            .expect("decode chest map");
            assert!(
                !entity_layer_records(&decoded, &item_layer.key).is_empty(),
                "map 76 has chest records"
            );
            let encoded = eostudio_formats::emf::encode_map(
                &maps_schema,
                eostudio_formats::emf::EMF_LAYOUT,
                "00076.emf",
                &decoded,
            )
            .expect("encode chest map");
            let mut original = bytes.clone();
            eostudio_formats::emf::normalize_name_padding(&mut original);
            assert_eq!(
                encoded, original,
                "chest records round-trip byte-identically"
            );
        }
    }
}

fn ui_selected_row(h: &mut Harness<App>, list: Handle<bevel::ListView<Msg>>) -> Option<usize> {
    h.ui()[list].selection()
}

#[test]
fn fb4_blank_palette_tile_is_first_hovers_and_paints_fill_behaviour() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("fb4-blank-palette") else {
        eprintln!("skipping blank palette test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let map_key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("map schema").clone();
    let ground_def = schema
        .graphic_layer("ground")
        .expect("ground layer")
        .clone();
    // Give the map a fill tile so clearing an explicit cell visibly falls back
    // to the client's fill-tile behaviour.
    let fill = 11i32;
    let old_fill = project_map(&h, &map_key)
        .header
        .get("fill_tile")
        .cloned()
        .unwrap_or(Value::Int(0));
    h.send(Msg::Command(CommandMsg::Apply {
        doc: base_doc.clone(),
        command: Command::SetMapHeader {
            map: map_key.clone(),
            path: FieldPath::new("fill_tile"),
            old: old_fill,
            new: Value::Int(i64::from(fill)),
        },
        coalesce: false,
    }));
    h.render();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    let _ = h.render();
    let canvas = h
        .app()
        .palette_dock
        .as_ref()
        .expect("palette")
        .canvas
        .expect("graphic palette canvas");
    let rect = h.widget_rect(canvas).expect("palette canvas visible");
    let blank = Point::new(rect.x + 18, rect.y + 18);
    h.pointer_move(blank);
    let _ = h.render();
    assert_eq!(
        h.ui()[canvas].hint_text(),
        "Blank — no ground; overrides the fill tile",
        "the first palette cell hovers as Blank (no ground)"
    );
    // Paint an explicit tile, then pick Blank from the palette and paint over
    // it: an explicit 0 overrides the fill tile (no ground drawn).
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 9,
        },
    );
    click_tile(&mut h, &doc, (2, 2));
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &map_key), "ground", 2, 2),
        Some(9)
    );
    h.click(blank);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb5-maps-ground-blank-palette.png");
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("ground"),
        0,
        "clicking the first cell selects graphic value 0"
    );
    click_tile(&mut h, &doc, (2, 2));
    let map = project_map(&h, &map_key);
    assert_eq!(
        map_model::graphic_cell(&map, "ground", 2, 2),
        Some(0),
        "painting Blank stores an explicit 0 that overrides the fill tile"
    );
    assert_eq!(
        map_model::layer_fill_tile(&map, &ground_def),
        fill,
        "the map's fill tile stays configured"
    );
    // Only the Eraser removes the explicit 0 entry so the fill tile shows.
    send_tool(&mut h, &doc, Tool::Eraser);
    click_tile(&mut h, &doc, (2, 2));
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &map_key), "ground", 2, 2),
        None,
        "the Eraser removes the explicit entry"
    );
    // Only the Ground layer (the one with the map fill field) has the blank
    // tile; other layers start directly at their first real graphic.
    let objects_def = schema
        .graphic_layer("objects")
        .expect("objects layer")
        .clone();
    let objects_graphics = palette::graphic_palette_graphics(&project, &objects_def);
    assert!(objects_def.fill_field.is_none());
    send_layer(&mut h, &doc, LayerId::Graphic("objects".to_owned()));
    let _ = h.render();
    let palette = h.app().palette_dock.as_ref().expect("palette");
    assert_eq!(
        palette.tile_count(),
        objects_graphics.len(),
        "no blank cell on the Objects palette"
    );
    let canvas = palette.canvas.expect("objects palette canvas");
    let rect = h.widget_rect(canvas).expect("objects palette visible");
    h.pointer_move(Point::new(rect.x + 18, rect.y + 18));
    let _ = h.render();
    assert_ne!(
        h.ui()[canvas].hint_text(),
        "Blank — no ground; overrides the fill tile",
        "the Objects palette has no Blank cell"
    );
    h.click(Point::new(rect.x + 18, rect.y + 18));
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("objects"),
        objects_graphics[0],
        "clicking the first Objects cell selects its first real graphic"
    );
    // Every non-Ground graphic layer omits the blank cell.
    let graphic_layers: Vec<String> = schema
        .map
        .as_ref()
        .expect("map schema")
        .graphic_layers
        .iter()
        .filter(|layer| layer.key != "ground")
        .map(|layer| layer.key.clone())
        .collect();
    for layer in graphic_layers {
        send_layer(&mut h, &doc, LayerId::Graphic(layer.clone()));
        let _ = h.render();
        let def = schema.graphic_layer(&layer).expect("layer def");
        let expected = palette::graphic_palette_graphics(&project, def).len();
        assert_eq!(
            h.app().palette_dock.as_ref().expect("palette").tile_count(),
            expected,
            "{layer} palette has no blank cell"
        );
    }
}

#[test]
fn fb5_maps_shared_graphic_selection_and_ground_only_blank() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("fb5-maps-shared-selection") else {
        eprintln!("skipping map shared selection test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    // Wall layers share gfx006: selecting on Down Wall carries to Right Wall.
    let wall = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "down_wall")
        .expect("down wall");
    let wall_graphics = palette::graphic_palette_graphics(&project, wall);
    let first = wall_graphics[0];
    let second = *wall_graphics.get(1).unwrap_or(&first);
    send_layer(&mut h, &doc, LayerId::Graphic("down_wall".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "down_wall".to_owned(),
            graphic: first,
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("right_wall"),
        first,
        "Right Wall keeps the graphic selected on Down Wall"
    );
    send_layer(&mut h, &doc, LayerId::Graphic("right_wall".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "right_wall".to_owned(),
            graphic: second,
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("down_wall"),
        second,
        "a choice on Right Wall carries back to Down Wall"
    );
    // A different graphics file keeps its own remembered selection.
    let objects = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "objects")
        .expect("objects layer");
    let object_graphics = palette::graphic_palette_graphics(&project, objects);
    let object_choice = *object_graphics.last().expect("object graphics");
    send_layer(&mut h, &doc, LayerId::Graphic("objects".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "objects".to_owned(),
            graphic: object_choice,
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("objects"),
        object_choice
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("down_wall"),
        second,
        "switching to Objects keeps the wall layers' selection"
    );
    send_layer(&mut h, &doc, LayerId::Graphic("down_wall".to_owned()));
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("down_wall"),
        second
    );
    // Overlay and Overlay 2 share gfx005 too.
    let overlay = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "overlay")
        .expect("overlay");
    let overlay_graphics = palette::graphic_palette_graphics(&project, overlay);
    let overlay_choice = overlay_graphics[0];
    send_layer(&mut h, &doc, LayerId::Graphic("overlay".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "overlay".to_owned(),
            graphic: overlay_choice,
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("overlay2"),
        overlay_choice,
        "layers sharing gfx005 share one palette selection"
    );
    // Ground and Top share gfx003, but picking Ground's blank cell only
    // affects Ground and leaves Top's remembered real graphic intact.
    let ground = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "ground")
        .expect("ground");
    let ground_graphics = palette::graphic_palette_graphics(&project, ground);
    let ground_choice = ground_graphics[0];
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: ground_choice,
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("top"),
        ground_choice,
        "Top shares the real tile selected on Ground"
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 0,
        },
    );
    assert_eq!(map_doc_at(&h, &doc).edit.graphic_selected("ground"), 0);
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("top"),
        ground_choice,
        "Ground's blank cell does not leak to Top"
    );
}

#[test]
fn fb5_maps_blank_ground_fill_bucket_writes_explicit_zero() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("fb5-maps-blank-fill") else {
        eprintln!("skipping blank fill bucket test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let map_key = create_small_map(&mut h, &base_doc, 4, 4);
    let doc = DocKey::Map(map_key.clone());
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 0,
        },
    );
    send_tool(&mut h, &doc, Tool::Fill);
    click_tile(&mut h, &doc, (0, 0));
    let map = project_map(&h, &map_key);
    for tile in [(0, 0), (2, 2), (4, 4)] {
        assert_eq!(
            map_model::graphic_cell(&map, "ground", tile.0, tile.1),
            Some(0),
            "Fill Bucket with Blank stores explicit 0 at {tile:?}"
        );
    }
}

#[test]
fn fb4_fill_bucket_250x250_map_is_fast() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("fb4-fill-perf") else {
        eprintln!("skipping fill perf test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    // Header width/height are highest tile coordinates: 249 gives 250 tiles.
    let map_key = create_small_map(&mut h, &base_doc, 249, 249);
    let doc = DocKey::Map(map_key.clone());
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 5,
        },
    );
    send_tool(&mut h, &doc, Tool::Fill);
    let (point, _) = center_tile(&mut h, &doc, (125, 125));
    let undo_before = doc_index(&h, &doc);
    let undo_len = h.app().documents[undo_before].undo.len();
    let started = Instant::now();
    h.click(point);
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    let _ = h.render();
    perf_budget("fill bucket 250x250 map", elapsed, 200.0, true);
    let map = project_map(&h, &map_key);
    assert_eq!(
        map_model::graphic_cell(&map, "ground", 0, 0),
        Some(5),
        "fill covers the first tile"
    );
    assert_eq!(
        map_model::graphic_cell(&map, "ground", 249, 249),
        Some(5),
        "fill covers the last tile"
    );
    assert_eq!(
        h.app().documents[undo_before].undo.len(),
        undo_len + 1,
        "the fill is one undo step"
    );
}

// ---------------------------------------------------------------------------
// W2: project-wide commands preserve open map state; resize; clipboard scope
// ---------------------------------------------------------------------------

fn w2_drag_select(h: &mut Harness<App>, doc: &DocKey, from: (i32, i32), to: (i32, i32)) {
    let mid = ((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    let _ = center_tile(h, doc, mid);
    let (p1, _) = m47_v1_map_tile_point(h, doc, from).expect("selection start visible");
    let (p2, _) = m47_v1_map_tile_point(h, doc, to).expect("selection end visible");
    h.pointer_move(p1);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(p2);
    h.mouse_button(MouseButton::Left, false);
    h.render();
}

#[test]
fn w2_c1_project_commands_preserve_map_view_tool_selection_undo_and_dirty() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("w2-c1-preserve") else {
        eprintln!("skipping w2_c1: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let ground_key = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.fill_field.is_some())
        .or_else(|| map_schema.graphic_layers.first())
        .map(|layer| layer.key.clone())
        .expect("a graphic layer");
    let other_layer = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key != ground_key)
        .map(|layer| layer.key.clone())
        .expect("a second graphic layer");
    let map = project.map_documents.get(&map_key).expect("map");
    let tile = map.graphic_layers[&ground_key]
        .rows
        .iter()
        .find_map(|row| {
            row.tiles
                .iter()
                .find(|tile| tile.graphic != 0)
                .map(|tile| (tile.x, row.y))
        })
        .expect("map has ground content");

    // Set zoom, selection, layer, tool and brush shape before one stroke.
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc.clone(),
        zoom: 125,
    }));
    h.render();
    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, tile, (tile.0 + 1, tile.1 + 1));
    assert!(
        map_doc_at(&h, &doc).edit.selection.is_some(),
        "selection exists before the project command"
    );
    send_layer(&mut h, &doc, LayerId::Graphic(ground_key.clone()));
    send_tool(&mut h, &doc, Tool::Eraser);
    h.send(Msg::View(ViewMsg::SetBrushShapePreset(3)));
    h.render();
    {
        let _ = center_tile(&mut h, &doc, tile);
    }
    let before_stroke = project_map(&h, &map_key);
    click_tile(&mut h, &doc, tile);
    // Use a non-default active layer after the stroke so preservation is visible.
    send_layer(&mut h, &doc, LayerId::Graphic(other_layer));
    let snapshot = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("map document");
        let map_doc = document.map.as_ref().expect("map view");
        (
            map_doc.camera,
            map_doc.center,
            map_doc.zoom,
            map_doc.edit.active_layer.clone(),
            map_doc.edit.tool,
            map_doc.edit.shape.clone(),
            map_doc.edit.selection,
            document.undo.len(),
            document.undo.cursor(),
            document.save_cursor,
            document.dirty,
            document.panel,
        )
    };
    assert_eq!(snapshot.7, 1, "one stroke is one undo step");
    assert!(snapshot.10, "the map tab is dirty after the stroke");

    // Project-wide command: create an item (rebuilds open documents/tree).
    let items_before = h
        .app()
        .open
        .as_ref()
        .expect("project")
        .project
        .tables
        .get("items")
        .map_or(0, |items| items.len());
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::New,
        node_key: "table:items".to_owned(),
    }));
    let _ = h.render();
    let _ = h.render();
    let items_after = h
        .app()
        .open
        .as_ref()
        .expect("project")
        .project
        .tables
        .get("items")
        .map_or(0, |items| items.len());
    assert_eq!(items_after, items_before + 1, "creating an item succeeded");

    {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == doc)
            .expect("map document stays open");
        let map_doc = document.map.as_ref().expect("map view");
        assert_eq!(map_doc.camera, snapshot.0, "camera preserved");
        assert_eq!(map_doc.center, snapshot.1, "centre preserved");
        assert_eq!(map_doc.zoom, snapshot.2, "zoom preserved");
        assert_eq!(
            map_doc.edit.active_layer, snapshot.3,
            "active layer preserved"
        );
        assert_eq!(map_doc.edit.tool, snapshot.4, "tool preserved");
        assert_eq!(map_doc.edit.shape, snapshot.5, "brush shape preserved");
        assert_eq!(map_doc.edit.selection, snapshot.6, "selection preserved");
        assert_eq!(document.undo.len(), snapshot.7, "undo stack preserved");
        assert_eq!(document.undo.cursor(), snapshot.8, "undo cursor preserved");
        assert_eq!(document.save_cursor, snapshot.9, "save cursor preserved");
        assert!(document.dirty, "dirty marker preserved");
    }
    assert!(
        h.ui()[snapshot.11].is_dirty(),
        "tab still shows the dirty marker"
    );

    // Undo on the map document still undoes the stroke.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &map_key),
        before_stroke,
        "one undo restores the map before the stroke"
    );

    // A map key rename rebuilds the tab under a new panel id but carries the
    // complete view, tool, selection and undo history over.
    let new_key = Key::new(format!("w2_{}", map_key.as_str())).expect("valid map key");
    h.send(Msg::Tree(TreeMsg::ContextAction {
        action: TreeAction::RenameKey,
        node_key: format!("map:{}", map_key.as_str()),
    }));
    let _ = h.render();
    assert!(h.app().rename_key_dialog.is_some(), "rename dialog opens");
    h.send(Msg::Tree(TreeMsg::RenameKeyText(new_key.to_string())));
    h.send(Msg::Tree(TreeMsg::RenameKeyResult(bevel::ModalResult::Ok)));
    let _ = h.render();
    let _ = h.render();
    assert!(
        h.app()
            .open
            .as_ref()
            .expect("project")
            .project
            .map_documents
            .contains_key(&new_key),
        "map renamed"
    );
    let renamed_doc = DocKey::Map(new_key.clone());
    let (panel, undo_len, undo_cursor) = {
        let document = h
            .app()
            .documents
            .iter()
            .find(|document| document.key == renamed_doc)
            .expect("renamed map document open");
        let map_doc = document.map.as_ref().expect("map view");
        assert_eq!(map_doc.camera, snapshot.0, "camera preserved across rename");
        assert_eq!(map_doc.center, snapshot.1, "centre preserved across rename");
        assert_eq!(map_doc.zoom, snapshot.2, "zoom preserved across rename");
        assert_eq!(
            map_doc.edit.active_layer, snapshot.3,
            "active layer preserved across rename"
        );
        assert_eq!(
            map_doc.edit.tool, snapshot.4,
            "tool preserved across rename"
        );
        assert_eq!(
            map_doc.edit.shape, snapshot.5,
            "shape preserved across rename"
        );
        assert_eq!(
            map_doc.edit.selection, snapshot.6,
            "selection preserved across rename"
        );
        (document.panel, document.undo.len(), document.undo.cursor())
    };
    assert_eq!(undo_len, snapshot.7, "undo entries preserved");
    assert_eq!(undo_cursor, 0, "undo cursor preserved");
    assert_eq!(
        h.ui()[panel].panel_id(),
        renamed_doc.panel_id(),
        "tab panel id follows the renamed map key"
    );
}

#[test]
fn w2_c2_resize_confirm_counts_removes_outside_content_and_one_undo_restores() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("w2-c2-resize") else {
        eprintln!("skipping w2_c2: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let old_map = project_map(&h, &map_key);
    let schema = h
        .app()
        .open
        .as_ref()
        .expect("project")
        .project
        .map_schema()
        .expect("maps schema")
        .clone();
    let (width_spin, height_spin) = {
        let props = h
            .app()
            .properties_dock
            .as_ref()
            .expect("Map Properties dock");
        let size = props.size.as_ref().expect("size widgets");
        (size.width, size.height)
    };
    let (new_width_tiles, new_height_tiles) = (2, 2);
    let (new_width, new_height) = (new_width_tiles - 1, new_height_tiles - 1);
    h.ui()[width_spin].set_value(new_width_tiles);
    h.ui()[height_spin].set_value(new_height_tiles);
    let plan = edit::plan_map_resize(
        &h.app().open.as_ref().expect("project").project,
        &map_key,
        new_width,
        new_height,
    )
    .expect("resize plan");
    assert!(
        plan.has_removals(),
        "shrinking the town map removes content"
    );
    let expected_rows = crate::map_edit::properties::resize_removal_rows(&schema, &plan.summary);
    assert!(
        expected_rows.iter().any(|(kind, _)| kind.contains("tiles")),
        "resize summary counts tiles: {expected_rows:?}"
    );
    assert!(
        expected_rows
            .iter()
            .any(|(kind, _)| !kind.contains("tiles")),
        "resize summary counts entity kinds: {expected_rows:?}"
    );

    h.send(Msg::Map(MapMsg::ResizeRequest { doc: doc.clone() }));
    let _ = h.render();
    let _ = h.render();
    assert!(h.app().map_resize_dialog.is_some());
    let labels: Vec<String> = h
        .widgets::<Label>()
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Resizing to 2 × 2")),
        "confirmation explains the new size: {labels:?}"
    );
    let list = h
        .widgets::<bevel::ListView<Msg>>()
        .into_iter()
        .find(|list| h.ui()[*list].len() == expected_rows.len())
        .expect("resize confirmation removal list");
    assert_eq!(
        h.ui()[list].columns().len(),
        2,
        "plain two-column removal list"
    );
    for (row, (kind, count)) in expected_rows.iter().enumerate() {
        let item = h.ui()[list].item(row);
        assert_eq!(item.text(0), kind, "removal list kind");
        assert_eq!(
            item.text(1),
            crate::display::grouped_number(*count),
            "removal list count has thousands separators"
        );
    }
    assert!(
        expected_rows.iter().any(
            |(_, count)| *count >= 1000 && crate::display::grouped_number(*count).contains(',')
        ),
        "the town map shrink includes a thousands-separated count"
    );
    // Cancel leaves the map untouched.
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(h.app().map_resize_dialog.is_none());
    assert_eq!(project_map(&h, &map_key), old_map, "cancel keeps the map");

    // Confirm the resize through the modal button.
    h.ui()[width_spin].set_value(new_width_tiles);
    h.ui()[height_spin].set_value(new_height_tiles);
    h.send(Msg::Map(MapMsg::ResizeRequest { doc: doc.clone() }));
    let _ = h.render();
    let dialog_form = h
        .app()
        .map_resize_dialog
        .expect("Resize Map confirmation opens again");
    let form_rect = h.form_rect(dialog_form).expect("dialog rect");
    let button = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.ui()[*button].caption().replace('&', "") == "Resize"
                && h.widget_rect(*button).is_some_and(|rect| {
                    rect.x >= form_rect.x
                        && rect.y >= form_rect.y
                        && rect.x < form_rect.right()
                        && rect.y < form_rect.bottom()
                })
        })
        .expect("Resize button in confirmation");
    h.click_widget(button);
    let _ = h.render();
    let _ = h.render();
    let resized = project_map(&h, &map_key);
    assert_eq!(map_model::map_width(&resized, &schema), new_width);
    assert_eq!(map_model::map_height(&resized, &schema), new_height);
    for layer in resized.graphic_layers.values() {
        for row in &layer.rows {
            for tile in &row.tiles {
                assert!(
                    tile.x >= 0 && row.y >= 0 && tile.x <= new_width && row.y <= new_height,
                    "no graphic tile remains outside the new bounds: ({}, {})",
                    tile.x,
                    row.y
                );
            }
        }
    }
    for layer in resized.grid_layers.values() {
        for row in &layer.rows {
            for tile in &row.tiles {
                assert!(
                    tile.x >= 0 && row.y >= 0 && tile.x <= new_width && row.y <= new_height,
                    "no grid tile remains outside the new bounds: ({}, {})",
                    tile.x,
                    row.y
                );
            }
        }
    }
    for layer in &schema.map.as_ref().expect("map schema").entity_layers {
        for record in resized.entity_layers.get(&layer.key).into_iter().flatten() {
            if let Some((x, y)) = entity_coord(&layer.fields, record) {
                assert!(
                    x >= 0 && y >= 0 && x <= new_width && y <= new_height,
                    "no entity remains outside the new bounds: ({x}, {y})"
                );
            }
        }
    }
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Resized map to 2×2") && message.contains("removed"),
        "status reports what resize removed: {message}"
    );

    // One undo restores every removed tile, spec and entity.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &map_key),
        old_map,
        "one undo restores the whole map after resize"
    );
}

#[test]
fn w2_c6_clipboard_scope_reports_and_respects_hidden_layers() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("w2-c6-clipboard") else {
        eprintln!("skipping w2_c6: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let map_key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("project").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let ground_key = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.fill_field.is_some())
        .or_else(|| map_schema.graphic_layers.first())
        .map(|layer| layer.key.clone())
        .expect("ground layer");
    let ground_label = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == ground_key)
        .map(|layer| layer.label.clone())
        .unwrap_or_else(|| ground_key.clone());
    // Paint one ground tile, then hide the ground layer.
    send_layer(&mut h, &doc, LayerId::Graphic(ground_key.clone()));
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: ground_key.clone(),
            graphic: 7,
        },
    );
    click_tile(&mut h, &doc, (2, 2));
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &map_key), &ground_key, 2, 2),
        Some(7)
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Graphic(ground_key.clone()),
            visible: false,
        },
    );
    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, (1, 1), (3, 3));

    // Default (visible layers): hidden Ground is skipped and named.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: crate::map_edit::clipboard::ClipboardScope::VisibleLayers,
        },
    );
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    let clipboard = h.app().clipboard.clone().expect("clipboard");
    assert!(
        clipboard
            .layers
            .iter()
            .all(|layer| layer.layer_id() != LayerId::Graphic(ground_key.clone())),
        "default copy skips the hidden ground layer"
    );
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Copied 3×3 tiles")
            && message.contains("skipped hidden")
            && message.contains(&ground_label),
        "copy status names skipped hidden layer: {message}"
    );

    // Explicit All Layers includes hidden Ground and says so.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: crate::map_edit::clipboard::ClipboardScope::AllLayers,
        },
    );
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    let clipboard = h.app().clipboard.clone().expect("clipboard");
    assert!(
        clipboard
            .layers
            .iter()
            .any(|layer| layer.layer_id() == LayerId::Graphic(ground_key.clone())),
        "All Layers includes the hidden ground layer"
    );
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("all layers")
            && message.contains("hidden included")
            && message.contains(&ground_label),
        "all-layers copy status names the hidden layer included: {message}"
    );

    // Active Layer copies only the active hidden layer and reports it.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: crate::map_edit::clipboard::ClipboardScope::ActiveLayer,
        },
    );
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();
    let clipboard = h.app().clipboard.clone().expect("clipboard");
    assert_eq!(clipboard.layers.len(), 1);
    assert_eq!(
        clipboard.layers[0].layer_id(),
        LayerId::Graphic(ground_key.clone())
    );
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("active layer")
            && message.contains("hidden included")
            && message.contains("skipped"),
        "active-layer copy status names the layer and skipped layers: {message}"
    );

    // Copy all layers again for the destination paste checks.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: crate::map_edit::clipboard::ClipboardScope::AllLayers,
        },
    );
    h.send(Msg::Menu(MenuMsg::Copy));
    let _ = h.render();

    let dest_key = create_small_map(&mut h, &base_doc, 8, 8);
    let dest_doc = DocKey::Map(dest_key.clone());
    send_edit(
        &mut h,
        &dest_doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Graphic(ground_key.clone()),
            visible: false,
        },
    );
    // Default visible-layer paste skips hidden destination Ground and names it.
    send_edit(
        &mut h,
        &dest_doc,
        MapEditMsg::SetClipboardScope {
            scope: crate::map_edit::clipboard::ClipboardScope::VisibleLayers,
        },
    );
    let (point, _) = center_tile(&mut h, &dest_doc, (4, 4));
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    h.pointer_move(point);
    let _ = h.render();
    h.click(point);
    let _ = h.render();
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &dest_key), &ground_key, 5, 5),
        None,
        "default paste does not include the hidden ground layer"
    );
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Pasted 3×3 tiles")
            && message.contains("skipped hidden")
            && message.contains(&ground_label),
        "paste status names skipped hidden layer: {message}"
    );

    // All-layers paste includes hidden destination Ground, with a status note.
    send_edit(
        &mut h,
        &dest_doc,
        MapEditMsg::SetClipboardScope {
            scope: crate::map_edit::clipboard::ClipboardScope::AllLayers,
        },
    );
    let (point, _) = center_tile(&mut h, &dest_doc, (4, 4));
    h.send(Msg::Menu(MenuMsg::Paste));
    let _ = h.render();
    h.pointer_move(point);
    let _ = h.render();
    h.click(point);
    let _ = h.render();
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &dest_key), &ground_key, 5, 5),
        Some(7),
        "All Layers paste includes hidden destination Ground"
    );
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Pasted 3×3 tiles")
            && message.contains("hidden included")
            && message.contains(&ground_label),
        "paste status names the hidden layer included: {message}"
    );
}

// ---------------------------------------------------------------------------
// r2-maps: map editing never damages work
// ---------------------------------------------------------------------------

fn r2_map_cell(h: &Harness<App>, key: &Key, layer: &str, tile: (i32, i32)) -> Option<i32> {
    map_model::graphic_cell(&project_map(h, key), layer, tile.0, tile.1)
}

#[test]
fn r2_maps_double_click_opens_without_painting_or_undo() {
    let Some((_temp, _hooks, mut h, town_key, project)) = open_town_fixture("r2-dbl") else {
        eprintln!("skipping r2 double click test: test data missing");
        return;
    };
    let (source_key, warp_tile, dest_key, _) =
        find_visible_warp(&project).expect("a warp with a destination");
    assert_ne!(source_key, dest_key);
    let source_doc = DocKey::Map(source_key.clone());
    if !h.app().documents.iter().any(|doc| doc.key == source_doc) {
        m47_v1_open_map(&mut h, &source_key);
    }
    // Put a known ground tile under the warp so Eraser and Fill have work to do.
    let schema = project.map_schema().expect("maps schema").clone();
    let ground_key = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .map(|layer| layer.key.clone())
        .unwrap_or_else(|| "ground".to_owned());
    let old = map_model::graphic_cell(
        &project_map(&h, &source_key),
        &ground_key,
        warp_tile.0,
        warp_tile.1,
    );
    h.send(Msg::Command(CommandMsg::Apply {
        doc: source_doc.clone(),
        command: Command::SetMapGraphicTile {
            key: source_key.clone(),
            layer: ground_key.clone(),
            x: warp_tile.0,
            y: warp_tile.1,
            old,
            new: Some(5),
        },
        coalesce: false,
    }));
    let _ = h.render();
    let before_map = project_map(&h, &source_key);
    let before_undo = h.app().documents[doc_index(&h, &source_doc)].undo.len();
    let dest_doc = DocKey::Map(dest_key.clone());
    let dest_panel = dest_doc.panel_id();
    let _ = town_key;

    for tool in [Tool::Brush, Tool::Eraser, Tool::Fill, Tool::Select] {
        h.send(Msg::Document(DocumentMsg::Activate(source_doc.clone())));
        let _ = h.render();
        let _ = h.render();
        send_layer(&mut h, &source_doc, LayerId::Graphic(ground_key.clone()));
        send_edit(
            &mut h,
            &source_doc,
            MapEditMsg::SelectGraphicTile {
                layer: ground_key.clone(),
                graphic: 7,
            },
        );
        send_tool(&mut h, &source_doc, tool);
        center_tile(&mut h, &source_doc, warp_tile);
        let (point, _) = center_tile(&mut h, &source_doc, warp_tile);
        h.double_click(point);
        let _ = h.render();
        let _ = h.render();
        let after_map = project_map(&h, &source_key);
        assert_eq!(
            after_map, before_map,
            "{tool:?} double-click leaves the source map unchanged"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &source_doc)].undo.len(),
            before_undo,
            "{tool:?} double-click leaves no undo step"
        );
        let dock = h.app().dock;
        let active = h.ui()[dock].active_document_id().map(str::to_owned);
        assert_eq!(
            active.as_deref(),
            Some(dest_panel.as_str()),
            "{tool:?} double-click opens the warp destination"
        );
    }

    // Double-clicking a tile with no entity behaves as two normal clicks.
    let base_doc = DocKey::Map(town_key);
    let small_key = create_small_map(&mut h, &base_doc, 5, 5);
    let small_doc = DocKey::Map(small_key.clone());
    send_layer(&mut h, &small_doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &small_doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_tool(&mut h, &small_doc, Tool::Brush);
    let (point, _) = center_tile(&mut h, &small_doc, (2, 2));
    h.double_click(point);
    let _ = h.render();
    assert_eq!(
        r2_map_cell(&h, &small_key, "ground", (2, 2)),
        Some(7),
        "double-clicking an empty tile paints it"
    );
}

#[test]
fn r2_maps_live_strokes_finalize_on_every_interruption() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-live-strokes") else {
        eprintln!("skipping r2 live stroke test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();

    let prepare = |h: &mut Harness<App>, label: &str| -> (Key, DocKey) {
        let key = create_small_map(h, &base_doc, 8, 8);
        let doc = DocKey::Map(key.clone());
        send_layer(h, &doc, LayerId::Graphic("ground".to_owned()));
        send_edit(
            h,
            &doc,
            MapEditMsg::SelectGraphicTile {
                layer: "ground".to_owned(),
                graphic: 7,
            },
        );
        send_tool(h, &doc, Tool::Brush);
        eprintln!("prepared {label}");
        (key, doc)
    };
    let start_paint = |h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)| -> Point {
        let (point, _) = center_tile(h, doc, tile);
        h.pointer_move(point);
        h.pointer_down();
        let _ = h.render();
        point
    };

    // Ctrl+Z with the button down undoes the live stroke; moving on paints nothing more.
    {
        let (key, doc) = prepare(&mut h, "undo");
        let (pa, _) = center_tile(&mut h, &doc, (1, 1));
        h.click(pa);
        let _ = h.render();
        assert_eq!(r2_map_cell(&h, &key, "ground", (1, 1)), Some(7));
        let (pb, _) = center_tile(&mut h, &doc, (2, 1));
        h.pointer_move(pb);
        h.pointer_down();
        let _ = h.render();
        assert_eq!(r2_map_cell(&h, &key, "ground", (2, 1)), Some(7));
        h.press_key(InputKey::Char('z'), Modifiers::CTRL);
        let _ = h.render();
        assert_eq!(
            r2_map_cell(&h, &key, "ground", (2, 1)),
            None,
            "Ctrl+Z during the stroke undoes that stroke"
        );
        assert_eq!(
            r2_map_cell(&h, &key, "ground", (1, 1)),
            Some(7),
            "the earlier click stays"
        );
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "the live stroke is finished"
        );
        let (pc, _) = center_tile(&mut h, &doc, (3, 1));
        h.pointer_move(pc);
        let _ = h.render();
        assert_eq!(
            r2_map_cell(&h, &key, "ground", (3, 1)),
            None,
            "moving with the button still down paints nothing more"
        );
        h.pointer_up();
        let _ = h.render();
        assert_eq!(r2_map_cell(&h, &key, "ground", (3, 1)), None);
    }

    // Pressing a tool shortcut key mid-stroke finishes the stroke too.
    {
        let (key, doc) = prepare(&mut h, "shortcut");
        let (point, _) = center_tile(&mut h, &doc, (2, 2));
        h.pointer_move(point);
        h.pointer_down();
        let _ = h.render();
        h.press_key(InputKey::Char('s'), Modifiers::NONE);
        let _ = h.render();
        assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Select);
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "tool shortcut finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "shortcut stroke is one undo step"
        );
        let (other, _) = center_tile(&mut h, &doc, (4, 2));
        h.pointer_move(other);
        let _ = h.render();
        assert_eq!(r2_map_cell(&h, &key, "ground", (4, 2)), None);
        h.pointer_up();
        let _ = h.render();
    }

    // A toolbar tool change (ViewMsg::MapTool) also finishes the stroke.
    {
        let (key, doc) = prepare(&mut h, "toolbar-tool");
        let (point, _) = center_tile(&mut h, &doc, (2, 2));
        h.pointer_move(point);
        h.pointer_down();
        let _ = h.render();
        h.send(Msg::View(ViewMsg::MapTool(Tool::Eraser)));
        let _ = h.render();
        assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Eraser);
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "toolbar tool change finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "toolbar-change stroke is one undo step"
        );
        assert_eq!(r2_map_cell(&h, &key, "ground", (2, 2)), Some(7));
        h.pointer_up();
        let _ = h.render();
    }

    // Redo finishes the live stroke first as well.
    {
        let (key, doc) = prepare(&mut h, "redo");
        let (pa, _) = center_tile(&mut h, &doc, (1, 1));
        h.click(pa);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
        let (point, _) = center_tile(&mut h, &doc, (2, 2));
        h.pointer_move(point);
        h.pointer_down();
        let _ = h.render();
        h.press_key(InputKey::Char('y'), Modifiers::CTRL);
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "redo finishes the live stroke"
        );
        assert_eq!(
            r2_map_cell(&h, &key, "ground", (2, 2)),
            Some(7),
            "the live stroke stays after redo finalizes it"
        );
        h.pointer_up();
        let _ = h.render();
    }

    // Changing tool or layer finishes the live stroke as one undo step.
    {
        let (key, doc) = prepare(&mut h, "tool");
        let (point, _) = center_tile(&mut h, &doc, (2, 2));
        h.pointer_move(point);
        h.pointer_down();
        let _ = h.render();
        send_tool(&mut h, &doc, Tool::Eraser);
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "tool change finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "the stroke is one undo step"
        );
        let (other, _) = center_tile(&mut h, &doc, (4, 2));
        h.pointer_move(other);
        let _ = h.render();
        assert_eq!(r2_map_cell(&h, &key, "ground", (4, 2)), None);
        h.pointer_up();
        let _ = h.render();

        let (key2, doc2) = prepare(&mut h, "layer");
        let grid_key = schema
            .map
            .as_ref()
            .and_then(|map| map.grid_layers.first())
            .map(|layer| layer.key.clone())
            .expect("grid layer");
        let (point, _) = center_tile(&mut h, &doc2, (2, 2));
        h.pointer_move(point);
        h.pointer_down();
        let _ = h.render();
        send_layer(&mut h, &doc2, LayerId::Grid(grid_key));
        assert!(
            map_doc_at(&h, &doc2).edit.active_stroke.is_none(),
            "layer change finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc2)].undo.len(),
            1,
            "layer-change stroke is one undo step"
        );
        assert_eq!(r2_map_cell(&h, &key2, "ground", (2, 2)), Some(7));
        h.pointer_up();
        let _ = h.render();
    }

    // Save finishes the live stroke first.
    {
        let (key, doc) = prepare(&mut h, "save");
        let _ = start_paint(&mut h, &doc, (2, 2));
        h.send(Msg::Menu(MenuMsg::Save));
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "save finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "saved stroke is one undo step"
        );
        assert_eq!(r2_map_cell(&h, &key, "ground", (2, 2)), Some(7));
        assert!(
            !h.app().documents[doc_index(&h, &doc)].dirty,
            "saved cleanly"
        );
        h.pointer_up();
        let _ = h.render();
    }

    // Closing the tab finishes the live stroke before checking dirty.
    {
        let (_key, doc) = prepare(&mut h, "close");
        let _ = start_paint(&mut h, &doc, (2, 2));
        h.send(Msg::Menu(MenuMsg::CloseDocument));
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "closing finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "closed-tab stroke is one undo step"
        );
        assert!(
            h.app().pending_close.is_some(),
            "closing a live stroke asks before discarding it"
        );
        h.pointer_up();
        let _ = h.render();
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();
    }

    // Switching tabs finishes the live stroke.
    {
        let other_key = create_small_map(&mut h, &base_doc, 5, 5);
        let other_doc = DocKey::Map(other_key);
        let (key, doc) = prepare(&mut h, "switch");
        let _ = start_paint(&mut h, &doc, (2, 2));
        h.send(Msg::Document(DocumentMsg::Activate(other_doc)));
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "switching tab finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "tab-switch stroke is one undo step"
        );
        assert_eq!(r2_map_cell(&h, &key, "ground", (2, 2)), Some(7));
        h.pointer_up();
        let _ = h.render();
    }

    // Losing the mouse capture finishes the live stroke.
    {
        let (key, doc) = prepare(&mut h, "capture");
        let _ = start_paint(&mut h, &doc, (2, 2));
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
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).edit.active_stroke.is_none(),
            "losing capture finishes the stroke"
        );
        assert_eq!(
            h.app().documents[doc_index(&h, &doc)].undo.len(),
            1,
            "capture-loss stroke is one undo step"
        );
        assert_eq!(r2_map_cell(&h, &key, "ground", (2, 2)), Some(7));
        h.pointer_up();
        let _ = h.render();
    }
}

#[test]
fn r2_maps_file_changed_on_disk_mid_stroke_keeps_the_stroke_as_an_edit() {
    let Some((temp, _hooks, mut h, base_map)) = open_fixture("r2-stroke-disk") else {
        eprintln!("skipping r2 stroke disk change test: test data missing");
        return;
    };
    let key = create_small_map(&mut h, &DocKey::Map(base_map), 8, 8);
    let doc = DocKey::Map(key.clone());
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    h.send(Msg::Menu(MenuMsg::Save));
    let _ = h.render();
    let relative = format!("maps/{}.toml", key.as_str());
    let path = temp.path.join("project").join(&relative);
    let mut text = fs::read_to_string(&path).expect("saved map file");
    text.push_str("# changed outside\n");

    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.pointer_move(point);
    h.pointer_down();
    let _ = h.render();
    fs::write(&path, text).expect("change the map outside");
    h.send(Msg::Watch(crate::msg::WatchMsg::Changed {
        paths: vec![relative],
    }));
    let _ = h.render();
    assert!(
        h.app().changed_on_disk_dialog.is_some(),
        "a stroke still being drawn counts as an unsaved edit"
    );
    assert!(map_doc_at(&h, &doc).edit.active_stroke.is_none());
    assert_eq!(r2_map_cell(&h, &key, "ground", (2, 2)), Some(7));
    assert_eq!(h.app().documents[doc_index(&h, &doc)].undo.len(), 1);

    h.send(Msg::Watch(crate::msg::WatchMsg::ChangedOnDiskUse));
    let _ = h.render();
    h.pointer_up();
    let _ = h.render();
    assert_eq!(
        r2_map_cell(&h, &key, "ground", (2, 2)),
        None,
        "Use Disk drops the stroke with the other edits"
    );
    let document = &h.app().documents[doc_index(&h, &doc)];
    assert!(document.undo.is_empty() && !document.dirty);
}

#[test]
fn r2_maps_active_layer_is_always_drawn_and_specs_overlay_light() {
    let Some((_temp, _hooks, mut h, map_key, project)) = open_town_fixture("r2-active") else {
        eprintln!("skipping r2 active layer test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let ground_key = map_schema.graphic_layers[0].key.clone();
    let objects_key = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key != ground_key)
        .map(|layer| layer.key.clone())
        .expect("another graphic layer");
    let specs_key = map_schema.grid_layers[0].key.clone();
    let viewport = map_doc_at(&h, &doc).viewport;
    assert!(
        !map_doc_at(&h, &doc).show_specs,
        "Specs stays hidden by default in a newly opened map"
    );
    let _ = h.render();
    let spec_sprite = |h: &mut Harness<App>| {
        h.ui()[viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .filter(|sprite| {
                sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                    && (eostudio_render::map::SPEC_MARKER_BASE
                        ..eostudio_render::map::SPEC_MARKER_BASE + 256)
                        .contains(&sprite.src.id)
            })
            .count()
    };
    assert_eq!(
        spec_sprite(&mut h),
        0,
        "hidden Specs draws no spec glyphs by default"
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Grid(specs_key.clone()),
            visible: true,
        },
    );
    let _ = h.render();
    assert!(spec_sprite(&mut h) > 0, "shown Specs draws spec glyphs");
    let spec_alpha = h.ui()[viewport]
        .renderer()
        .scene()
        .sprites
        .iter()
        .find(|sprite| {
            sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                && (eostudio_render::map::SPEC_MARKER_BASE
                    ..eostudio_render::map::SPEC_MARKER_BASE + 256)
                    .contains(&sprite.src.id)
        })
        .and_then(|sprite| match sprite.blend {
            Blend::Alpha(alpha) => Some(alpha),
            _ => None,
        })
        .expect("spec glyph uses alpha blend");
    assert!(
        spec_alpha <= 110,
        "Specs overlay stays light enough to read the map: alpha {spec_alpha}"
    );

    // Active graphic layer stays drawn when its eye is off.
    send_layer(&mut h, &doc, LayerId::Graphic(ground_key.clone()));
    let _ = h.render();
    let all_before = h.ui()[viewport].renderer().scene().sprites.len();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Graphic(ground_key.clone()),
            visible: false,
        },
    );
    let _ = h.render();
    let all_active_hidden = h.ui()[viewport].renderer().scene().sprites.len();
    assert_eq!(
        all_active_hidden, all_before,
        "the active layer is still drawn while its eye is off"
    );
    {
        let layers = map_doc_at(&h, &doc).layers_ui.as_ref().expect("layers");
        assert!(!layers.row_visible(0), "the eye setting itself stays off");
        assert!(
            layers.row_active_hidden(0),
            "the layer list marks the active hidden layer as shown while active"
        );
        assert!(layers.row_shown(0));
    }
    send_layer(&mut h, &doc, LayerId::Graphic(objects_key));
    let _ = h.render();
    let all_other_active = h.ui()[viewport].renderer().scene().sprites.len();
    assert!(
        all_other_active < all_before,
        "the hidden layer is hidden again once another layer is active: {all_before} -> {all_other_active}"
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Graphic(ground_key),
            visible: true,
        },
    );

    // Active Specs layer stays drawn when its eye is off.
    send_layer(&mut h, &doc, LayerId::Grid(specs_key.clone()));
    let _ = h.render();
    assert!(spec_sprite(&mut h) > 0);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Grid(specs_key.clone()),
            visible: false,
        },
    );
    let _ = h.render();
    assert!(
        spec_sprite(&mut h) > 0,
        "active Specs stays drawn while its eye is off"
    );
    {
        let index = map_doc_at(&h, &doc)
            .layer_entries
            .iter()
            .position(|entry| entry.id == LayerId::Grid(specs_key.clone()))
            .expect("spec row");
        let layers = map_doc_at(&h, &doc).layers_ui.as_ref().expect("layers");
        assert!(!layers.row_visible(index), "the Specs eye stays off");
        assert!(
            layers.row_active_hidden(index),
            "the layer list shows Specs as drawn while active"
        );
    }
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    let _ = h.render();
    assert_eq!(
        spec_sprite(&mut h),
        0,
        "Specs is hidden again once another layer is active"
    );
}

#[test]
fn r2_maps_spawns_without_required_reference_cannot_be_painted() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-empty-spawn") else {
        eprintln!("skipping r2 empty spawn test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let small_key = create_small_map(&mut h, &base_doc, 5, 5);
    let doc = DocKey::Map(small_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn")
        .clone();
    let item_layer = entity_layer_by_role(&schema, "item_spawn")
        .expect("item spawn")
        .clone();
    let warp_layer = entity_layer_by_role(&schema, "warp").expect("warp").clone();
    let tile = (2, 2);

    // NPC spawn with no NPC chosen: blocked, NoDrop cursor, status says why.
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.key.clone()));
    let npc_field = npc_layer
        .fields
        .iter()
        .find(|field| field.reference.is_some())
        .expect("npc reference field")
        .name
        .clone();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: npc_field.clone(),
            value: RefValue::None,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    let (point, _) = center_tile(&mut h, &doc, tile);
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(
        h.cursor(),
        bevel::Cursor::NoDrop,
        "the cursor shows painting is not possible"
    );
    let status = map_doc_at(&h, &doc).status;
    let specials = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        specials.contains("Choose an NPC first"),
        "map status bar says what to choose: {specials:?}"
    );
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    h.click(point);
    let _ = h.render();
    let map = project_map(&h, &small_key);
    assert!(
        map_model::entity_cell_records(&map, &npc_layer, tile.0, tile.1).is_empty(),
        "an NPC spawn with no NPC is not painted"
    );
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before,
        "blocked painting leaves no undo step"
    );
    let main_status = h.app().status;
    let main_message = h.ui()[main_status].text(0).unwrap_or("").to_owned();
    assert!(
        main_message.contains("Choose an NPC first"),
        "main status bar says what to choose: {main_message:?}"
    );

    // Choosing an NPC makes painting possible again.
    let npc_key = project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.keys().next().cloned())
        .expect("an NPC");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: npc_field,
            value: RefValue::Key(npc_key),
        },
    );
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::Crosshair);
    h.click(point);
    let _ = h.render();
    let map = project_map(&h, &small_key);
    assert!(
        !map_model::entity_cell_records(&map, &npc_layer, tile.0, tile.1).is_empty(),
        "choosing an NPC allows painting"
    );

    // Item spawn with no item chosen.
    send_layer(&mut h, &doc, LayerId::Entity(item_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: item_layer.key.clone(),
            path: item_layer
                .fields
                .iter()
                .find(|field| field.reference.is_some())
                .expect("item reference field")
                .name
                .clone(),
            value: RefValue::None,
        },
    );
    send_tool(&mut h, &doc, Tool::Fill);
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::NoDrop);
    let status = map_doc_at(&h, &doc).status;
    let specials = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        specials.contains("Choose an Item first"),
        "item spawns name their required reference: {specials:?}"
    );
    h.click(point);
    let _ = h.render();
    assert!(
        project_map(&h, &small_key)
            .entity_layers
            .get(&item_layer.key)
            .is_none_or(Vec::is_empty),
        "an item spawn with no item is not painted"
    );

    // Warp with no destination map chosen.
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    let map_field = warp_layer
        .fields
        .iter()
        .find_map(|field| match &field.ty {
            eostudio_core::schema::FieldType::Struct(subfields) => subfields
                .iter()
                .find(|sub| sub.reference.is_some())
                .map(|sub| format!("{}.{}", field.name, sub.name)),
            _ => None,
        })
        .expect("warp destination map field");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: warp_layer.key.clone(),
            path: map_field,
            value: RefValue::None,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::NoDrop);
    let status = map_doc_at(&h, &doc).status;
    let specials = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        specials.contains("Choose a Map first"),
        "warps name their required reference: {specials:?}"
    );
    h.click(point);
    let _ = h.render();
    assert!(
        project_map(&h, &small_key)
            .entity_layers
            .get(&warp_layer.key)
            .is_none_or(Vec::is_empty),
        "a warp with no destination map is not painted"
    );
}

#[test]
fn r2_maps_hiding_warps_or_signs_clears_markers_in_other_open_maps() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-stale-markers") else {
        eprintln!("skipping r2 stale markers test: test data missing");
        return;
    };
    let _ = base_map;
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    for role in ["warp", "sign"] {
        let Some(layer) = entity_layer_by_role(&schema, role).cloned() else {
            continue;
        };
        let mut candidates: Vec<(Key, (i32, i32))> = project
            .map_documents
            .iter()
            .filter_map(|(key, map)| {
                entity_layer_records(map, &layer.key)
                    .iter()
                    .find_map(|record| entity_coord(&layer.fields, record))
                    .map(|tile| (key.clone(), tile))
            })
            .collect();
        candidates.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
        if candidates.len() < 2 {
            continue;
        }
        let (key_a, tile_a) = candidates[0].clone();
        let (key_b, tile_b) = candidates[1].clone();
        let doc_a = m47_v1_open_map(&mut h, &key_a);
        center_tile(&mut h, &doc_a, tile_a);
        let doc_b = m47_v1_open_map(&mut h, &key_b);
        center_tile(&mut h, &doc_b, tile_b);
        h.send(Msg::Document(DocumentMsg::Activate(doc_a.clone())));
        let _ = h.render();
        let _ = h.render();
        let marker = match role {
            "warp" => eostudio_render::EditorOverlayKind::Warp.marker_ref(),
            _ => eostudio_render::EditorOverlayKind::Sign.marker_ref(),
        };
        let marker_count = |h: &mut Harness<App>, doc: &DocKey| {
            let viewport = map_doc_at(h, doc).viewport;
            h.ui()[viewport]
                .renderer()
                .scene()
                .sprites
                .iter()
                .filter(|sprite| sprite.src == marker)
                .count()
        };
        assert!(
            marker_count(&mut h, &doc_a) > 0,
            "{role} marker in first map"
        );
        assert!(
            marker_count(&mut h, &doc_b) > 0,
            "{role} marker in second map"
        );

        send_edit(
            &mut h,
            &doc_a,
            MapEditMsg::ToggleLayerVisibility {
                layer: LayerId::Entity(layer.key.clone()),
                visible: false,
            },
        );
        let _ = h.render();
        assert_eq!(
            marker_count(&mut h, &doc_a),
            0,
            "{role} markers hidden in the toggled map"
        );
        assert_eq!(
            marker_count(&mut h, &doc_b),
            0,
            "{role} markers hidden in the other open map too"
        );
        send_edit(
            &mut h,
            &doc_a,
            MapEditMsg::ToggleLayerVisibility {
                layer: LayerId::Entity(layer.key.clone()),
                visible: true,
            },
        );
        let _ = h.render();
        assert!(marker_count(&mut h, &doc_a) > 0, "{role} markers return");
        assert!(
            marker_count(&mut h, &doc_b) > 0,
            "{role} markers return in the other open map too"
        );
        // Leave the visibility on for the next role.
    }
}

#[test]
fn r2_maps_map_size_is_tiles_in_properties_and_resize() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-size-tiles") else {
        eprintln!("skipping r2 map size test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let command = edit::create_named_map_command(&project, "Fifty", 49, 49).expect("map command");
    let Command::CreateMap { key, .. } = &command else {
        panic!("CreateMap");
    };
    let key = key.clone();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: base_doc,
        command,
        coalesce: false,
    }));
    let _ = h.render();
    let doc = DocKey::Map(key.clone());
    m47_v1_open_map(&mut h, &key);
    let _ = h.render();
    let (props_panel, width_spin, height_spin, resize) = {
        let props = h
            .app()
            .properties_dock
            .as_ref()
            .expect("Map Properties dock");
        let size = props.size.as_ref().expect("size widgets");
        (props.panel, size.width, size.height, size.resize)
    };
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    assert_eq!(
        h.ui()[width_spin].get_value(),
        50,
        "a 50-tile-wide map shows 50 in Map Properties"
    );
    assert_eq!(
        h.ui()[height_spin].get_value(),
        50,
        "a 50-tile-high map shows 50 in Map Properties"
    );

    let _ = resize;
    h.ui()[width_spin].set_value(60);
    h.ui()[height_spin].set_value(60);
    h.send(Msg::Map(MapMsg::ResizeRequest { doc: doc.clone() }));
    let _ = h.render();
    let _ = h.render();
    let map = project_map(&h, &key);
    let schema = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .project
        .map_schema()
        .expect("maps schema")
        .clone();
    assert_eq!(
        map_model::map_width(&map, &schema),
        59,
        "60 tiles stores highest coordinate 59"
    );
    assert_eq!(map_model::map_height(&map, &schema), 59);
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Resized map to 60\u{00d7}60"),
        "status bar reports the size in tiles: {message}"
    );
    assert_eq!(h.ui()[width_spin].get_value(), 60);
    assert_eq!(h.ui()[height_spin].get_value(), 60);
    assert_eq!(map_doc_at(&h, &doc).key, key);
}

// ---------------------------------------------------------------------------
// r2-mapbuild: edit entities in place, chooser, return warps and Leads Here
// ---------------------------------------------------------------------------

fn r2_mb_apply(h: &mut Harness<App>, doc: &DocKey, command: Command) {
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command,
        coalesce: false,
    }));
    let _ = h.render();
}

fn r2_mb_warp_record(
    schema: &Schema,
    layer_key: &str,
    tile: (i32, i32),
    dest_map: &Key,
    dest_tile: (i32, i32),
    door: i64,
    level: i64,
) -> Record {
    let def = schema.entity_layer(layer_key).expect("warp layer");
    let mut record = map_model::entity_record(schema, layer_key, &[]);
    map_model::set_entity_coord(def, &mut record, tile.0, tile.1);
    crate::map_edit::set_record_value_path(
        &mut record,
        &def.fields,
        "to.map",
        Value::Ref(RefValue::Key(dest_map.clone())),
    );
    crate::map_edit::set_record_value_path(
        &mut record,
        &def.fields,
        "to.x",
        Value::Int(i64::from(dest_tile.0)),
    );
    crate::map_edit::set_record_value_path(
        &mut record,
        &def.fields,
        "to.y",
        Value::Int(i64::from(dest_tile.1)),
    );
    crate::map_edit::set_record_value_path(&mut record, &def.fields, "door", Value::Int(door));
    crate::map_edit::set_record_value_path(
        &mut record,
        &def.fields,
        "level_required",
        Value::Int(level),
    );
    record
}

fn r2_mb_focus_view(h: &mut Harness<App>, doc: &DocKey) {
    let viewport = map_doc_at(h, doc).viewport;
    h.focus_widget(viewport);
    let _ = h.render();
}

fn r2_mb_pick_warp_destination(h: &mut Harness<App>, tile: (i32, i32)) -> bevel::FormId {
    let pick_button = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette.stamp_coord_pick.expect("coord pick button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some(tile),
    }));
    let _ = h.render();
    let click_point = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point(tile);
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(click_point);
    let _ = h.render();
    h.app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("picking a destination offers a return warp")
}

fn r2_mb_activate(h: &mut Harness<App>, doc: &DocKey) {
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    let _ = h.render();
}

fn r2_mb_click_form_button(h: &mut Harness<App>, form: bevel::FormId, needle: &str) {
    let rect = h.form_rect(form).expect("dialog form rect");
    let button = h
        .widgets::<Button<Msg>>()
        .into_iter()
        .find(|button| {
            h.ui()[*button].caption().replace('&', "").contains(needle)
                && h.widget_rect(*button).is_some_and(|rect_button| {
                    rect_button.x >= rect.x
                        && rect_button.y >= rect.y
                        && rect_button.x < rect.right()
                        && rect_button.y < rect.bottom()
                })
        })
        .unwrap_or_else(|| panic!("button {needle:?} in dialog {form:?}"));
    h.click_widget(button);
    let _ = h.render();
    let _ = h.render();
}

#[test]
fn r2_mb_edit_entity_in_place_sign_chooser_and_brush_label() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-edit-in-place") else {
        eprintln!("skipping r2 edit-in-place test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let sign_def = entity_layer_by_role(&schema, "sign").unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let sign = |tile: (i32, i32), text: &str, title: i32| {
        let mut record = map_model::entity_record(&schema, &sign_def.key, &[]);
        map_model::set_entity_coord(&sign_def, &mut record, tile.0, tile.1);
        record.insert("string_data".into(), Value::Str(text.to_owned()));
        record.insert("title_length".into(), Value::Int(i64::from(title)));
        record
    };
    let commands = vec![
        Command::SetMapEntities {
            key: key.clone(),
            layer: sign_def.key.clone(),
            x: 2,
            y: 2,
            old: Vec::new(),
            new: vec![(0, sign((2, 2), "TitleMessage", 5))],
        },
        Command::SetMapEntities {
            key: key.clone(),
            layer: sign_def.key.clone(),
            x: 3,
            y: 3,
            old: Vec::new(),
            new: vec![(1, sign((3, 3), "TwoSign", 3))],
        },
        Command::SetMapEntities {
            key: key.clone(),
            layer: warp_def.key.clone(),
            x: 3,
            y: 3,
            old: Vec::new(),
            new: vec![(
                0,
                r2_mb_warp_record(&schema, &warp_def.key, (3, 3), &key, (4, 4), 0, 0),
            )],
        },
    ];
    r2_mb_apply(&mut h, &doc, Command::Composite(commands));
    center_tile(&mut h, &doc, (2, 2));
    send_layer(&mut h, &doc, LayerId::Entity(sign_def.key.clone()));
    let brush_title = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette
            .help_title
            .map(|label| h.ui()[label].caption().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(
        brush_title, "Brush: new sign",
        "other mode is Brush: new sign"
    );

    send_tool(&mut h, &doc, Tool::Select);
    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.click(point);
    let _ = h.render();
    let editing = map_doc_at(&h, &doc)
        .edit
        .editing
        .clone()
        .expect("clicking a sign with Select loads it for editing");
    assert_eq!(editing.layer, sign_def.key);
    assert_eq!(editing.tile, (2, 2));
    let editing_title = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette
            .help_title
            .map(|label| h.ui()[label].caption().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(
        editing_title, "Editing sign at 2, 2",
        "the form says Editing sign at 2, 2"
    );
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampSignTitle {
            layer: sign_def.key.clone(),
            text: "NewTitle".into(),
        },
    );
    let edited = project_map(&h, &key);
    let record = &map_model::entity_cell_records(&edited, &sign_def, 2, 2)[0];
    let text = map_model::sign_text(record);
    assert_eq!(text.title, "NewTitle");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before + 1,
        "one form edit is one undo step"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let undone = project_map(&h, &key);
    let record = &map_model::entity_cell_records(&undone, &sign_def, 2, 2)[0];
    assert_eq!(
        map_model::sign_text(record).title,
        "Title",
        "undo restores the map entity"
    );
    let synced = map_doc_at(&h, &doc)
        .edit
        .editing
        .as_ref()
        .and_then(|editing| editing.stamp.selected_record())
        .map(map_model::sign_text)
        .expect("editing form follows undo");
    assert_eq!(synced.title, "Title", "editing form follows undo");

    // Clicking an empty tile leaves editing mode and shows the Brush label.
    let (empty, _) = center_tile(&mut h, &doc, (5, 5));
    h.click(empty);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).edit.editing.is_none());
    let brush_title = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette
            .help_title
            .map(|label| h.ui()[label].caption().to_owned())
            .unwrap_or_default()
    };
    assert_eq!(brush_title, "Brush: new sign");

    // Several entities on one tile offer the shared chooser.
    let (both, _) = center_tile(&mut h, &doc, (3, 3));
    h.click(both);
    let _ = h.render();
    assert_eq!(
        h.app().map_edit_choices.len(),
        2,
        "a tile with a sign and a warp offers both entities"
    );
    let pick = h.app().map_pick;
    assert_eq!(h.ui()[pick].len(), 2);
    assert!(h.ui()[pick].is_open());
    let sign_row = h
        .app()
        .map_edit_choices
        .iter()
        .position(|choice| choice.layer == sign_def.key)
        .unwrap_or(0);
    h.send(Msg::Map(MapMsg::PickActivation(sign_row)));
    let _ = h.render();
    let editing = map_doc_at(&h, &doc)
        .edit
        .editing
        .as_ref()
        .expect("choosing an entity edits it in place");
    assert_eq!(editing.layer, sign_def.key);
    assert_eq!(editing.tile, (3, 3));
}

#[test]
fn r2_mb_return_warp_context_menu_conflict_kind_and_one_undo() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-return-warp") else {
        eprintln!("skipping r2 return warp test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_a = DocKey::Map(key_a.clone());
    let key_b = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_b = DocKey::Map(key_b.clone());
    r2_mb_activate(&mut h, &doc_a);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let sign_def = entity_layer_by_role(&schema, "sign").unwrap().clone();
    let warp = r2_mb_warp_record(&schema, &warp_def.key, (1, 1), &key_b, (3, 3), 2, 5);
    r2_mb_apply(
        &mut h,
        &doc_a,
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 1,
            y: 1,
            old: Vec::new(),
            new: vec![(0, warp)],
        },
    );
    // Right-click menu on a warp tile contains Create Return Warp.
    center_tile(&mut h, &doc_a, (1, 1));
    let (point, _) = center_tile(&mut h, &doc_a, (1, 1));
    h.right_click(point);
    let _ = h.render();
    let items: Vec<String> = h.menu_items().into_iter().map(|(c, _)| c).collect();
    assert!(
        items
            .iter()
            .any(|caption| caption.contains("Create Return Warp")),
        "tile menu offers Create Return Warp: {items:?}"
    );
    m47_v1_close_menus(&mut h);
    let before_b = project_map(&h, &key_b);
    let undo_before = h.app().documents[doc_index(&h, &doc_a)].undo.len();
    h.send(Msg::Map(MapMsg::CreateReturnWarp {
        doc: doc_a.clone(),
        tile: (1, 1),
    }));
    let _ = h.render();
    let after_b = project_map(&h, &key_b);
    let return_records = map_model::entity_layer_records(&after_b, &warp_def.key)
        .iter()
        .filter(|record| map_model::entity_coord(&warp_def.fields, record) == Some((3, 4)))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        return_records.len(),
        1,
        "return warp is placed one tile off the landing tile"
    );
    let return_record = &return_records[0];
    assert_eq!(
        crate::map_edit::record_value_path(return_record, "to.map"),
        Some(&Value::Ref(RefValue::Key(key_a.clone())))
    );
    assert_eq!(
        crate::map_edit::record_value_path(return_record, "to.x"),
        Some(&Value::Int(1)),
        "return destination is one tile off the clicked warp tile in y"
    );
    assert_eq!(
        crate::map_edit::record_value_path(return_record, "to.y"),
        Some(&Value::Int(2))
    );
    assert_eq!(
        crate::map_edit::record_value_path(return_record, "door"),
        Some(&Value::Int(2)),
        "return warp keeps the clicked warp's kind (door key)"
    );
    assert_eq!(
        crate::map_edit::record_value_path(return_record, "level_required"),
        Some(&Value::Int(5))
    );
    assert_eq!(
        h.app().documents[doc_index(&h, &doc_a)].undo.len(),
        undo_before + 1,
        "creating the return warp is one undo step"
    );
    r2_mb_focus_view(&mut h, &doc_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key_b),
        before_b,
        "undo removes the return warp"
    );
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Undid: Create return warp"),
        "undo menu names the return warp action"
    );

    // If every return candidate tile already has content, ask before writing.
    let mut sign_commands = Vec::new();
    for tile in [(3, 4), (4, 3), (3, 2), (2, 3)] {
        let mut sign = map_model::entity_record(&schema, &sign_def.key, &[]);
        map_model::set_entity_coord(&sign_def, &mut sign, tile.0, tile.1);
        sign.insert("string_data".into(), Value::Str("KeepRightHere".into()));
        sign.insert("title_length".into(), Value::Int(4));
        sign_commands.push(Command::SetMapEntities {
            key: key_b.clone(),
            layer: sign_def.key.clone(),
            x: tile.0,
            y: tile.1,
            old: Vec::new(),
            new: vec![(0, sign)],
        });
    }
    r2_mb_apply(&mut h, &doc_b, Command::Composite(sign_commands));
    let before_b = project_map(&h, &key_b);
    h.send(Msg::Map(MapMsg::CreateReturnWarp {
        doc: doc_a.clone(),
        tile: (1, 1),
    }));
    let _ = h.render();
    let pending_form = h
        .app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("occupied return tile asks first");
    assert!(
        h.widgets::<bevel::Label>().into_iter().any(|label| {
            h.ui()[label]
                .caption()
                .contains("Its warp will be replaced; other things on the tile stay")
        }),
        "the conflict prompt says what happens to the tile"
    );
    assert_eq!(
        project_map(&h, &key_b),
        before_b,
        "nothing written before asking"
    );
    // Cancel leaves the occupied destination untouched, then confirming creates it.
    r2_mb_click_form_button(&mut h, pending_form, "Cancel");
    assert!(
        h.app().pending_return_warp.is_none(),
        "Cancel closes the return-warp prompt"
    );
    assert_eq!(project_map(&h, &key_b), before_b, "Cancel writes nothing");
    h.send(Msg::Map(MapMsg::CreateReturnWarp {
        doc: doc_a.clone(),
        tile: (1, 1),
    }));
    let _ = h.render();
    let pending_form = h
        .app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("occupied return tile asks again");
    r2_mb_click_form_button(&mut h, pending_form, "Create Return Warp");
    let after_b = project_map(&h, &key_b);
    assert_eq!(
        map_model::entity_layer_records(&after_b, &warp_def.key)
            .iter()
            .filter(|record| map_model::entity_coord(&warp_def.fields, record) == Some((3, 4)))
            .count(),
        1,
        "confirming creates the return warp over the occupied tile"
    );
    assert!(
        map_model::entity_cell_records(&after_b, &sign_def, 3, 4).len() == 1,
        "other entity layers on the tile are kept"
    );
}

#[test]
fn r2_mb_picker_last_destination_and_return_warp_option_is_one_undo() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-picker-return") else {
        eprintln!("skipping r2 picker/return warp option test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_a = DocKey::Map(key_a.clone());
    let key_b = create_small_map(&mut h, &base_doc, 8, 8);
    r2_mb_activate(&mut h, &doc_a);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let warp = r2_mb_warp_record(&schema, &warp_def.key, (1, 1), &key_b, (3, 3), 1, 0);
    r2_mb_apply(
        &mut h,
        &doc_a,
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 1,
            y: 1,
            old: Vec::new(),
            new: vec![(0, warp)],
        },
    );
    // Coordinate picker defaults to the current map when a stamp has no map.
    send_layer(&mut h, &doc_a, LayerId::Entity(warp_def.key.clone()));
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::StampRefSet {
            layer: warp_def.key.clone(),
            path: "to.map".into(),
            value: RefValue::None,
        },
    );
    let pick_button = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette.stamp_coord_pick.expect("coord pick button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    assert_eq!(
        h.app()
            .coord_picker
            .as_ref()
            .map(|picker| picker.map_key.clone()),
        Some(key_a.clone()),
        "the picker starts on the current map, not the first map in the project"
    );
    // Choose map B in the picker; the choice becomes the last-used destination.
    let b_index = h
        .app()
        .coord_picker
        .as_ref()
        .unwrap()
        .map_entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&key_b))
        .expect("map B in picker");
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::MapPicked(
        b_index,
    )));
    let _ = h.render();
    assert_eq!(
        h.app()
            .coord_picker
            .as_ref()
            .map(|picker| picker.map_key.clone()),
        Some(key_b.clone())
    );
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::Result(
        bevel::ModalResult::Cancel,
    )));
    let _ = h.render();
    assert!(h.app().coord_picker.is_none());
    // A fresh picker for another map-less stamp starts on the last destination B.
    h.click_widget(pick_button);
    let _ = h.render();
    assert_eq!(
        h.app()
            .coord_picker
            .as_ref()
            .map(|picker| picker.map_key.clone()),
        Some(key_b.clone()),
        "the picker starts on the last-used destination"
    );
    // Make another map the last-used destination, then cancel the picker.
    let base_index = h
        .app()
        .coord_picker
        .as_ref()
        .unwrap()
        .map_entries
        .iter()
        .position(|entry| entry.key.as_ref() == Some(&base_map))
        .expect("base map in picker");
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::MapPicked(
        base_index,
    )));
    let _ = h.render();
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::Result(
        bevel::ModalResult::Cancel,
    )));
    let _ = h.render();

    // Restore the warp destination and edit it in place.
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::StampRefSet {
            layer: warp_def.key.clone(),
            path: "to.map".into(),
            value: RefValue::Key(key_b.clone()),
        },
    );
    send_tool(&mut h, &doc_a, Tool::Select);
    let (warp_point, _) = center_tile(&mut h, &doc_a, (1, 1));
    h.click(warp_point);
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc_a).edit.editing.is_some(),
        "clicking the warp edits it in place"
    );
    let pick_button = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette.stamp_coord_pick.expect("coord pick button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    let picker_key = h
        .app()
        .coord_picker
        .as_ref()
        .map(|picker| picker.map_key.clone())
        .expect("picker opens");
    assert_eq!(
        picker_key, key_b,
        "the stored warp destination wins over the last-used map"
    );
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some((4, 4)),
    }));
    let _ = h.render();
    let click_point = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point((4, 4));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(click_point);
    let _ = h.render();
    let pending_form = h
        .app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("picking a destination offers a return warp");
    let before_a = project_map(&h, &key_a);
    let before_b = project_map(&h, &key_b);
    let source_dest_before = entity_layer_records(&before_a, &warp_def.key)[0].clone();
    r2_mb_click_form_button(&mut h, pending_form, "Create Return Warp");
    let after_a = project_map(&h, &key_a);
    let source_after = &entity_layer_records(&after_a, &warp_def.key)[0];
    assert_ne!(
        crate::map_edit::record_value_path(source_after, "to.x"),
        crate::map_edit::record_value_path(&source_dest_before, "to.x"),
        "picked destination changed the source warp"
    );
    assert_eq!(
        crate::map_edit::record_value_path(source_after, "to.x"),
        Some(&Value::Int(4))
    );
    assert_eq!(
        crate::map_edit::record_value_path(source_after, "to.y"),
        Some(&Value::Int(4))
    );
    let after_b = project_map(&h, &key_b);
    let back = entity_layer_records(&after_b, &warp_def.key)
        .iter()
        .find(|record| map_model::entity_coord(&warp_def.fields, record) == Some((4, 5)))
        .cloned()
        .expect("return warp on B one tile off the new landing tile");
    assert_eq!(
        crate::map_edit::record_value_path(&back, "to.map"),
        Some(&Value::Ref(RefValue::Key(key_a.clone())))
    );
    let undo_len = h.app().documents[doc_index(&h, &doc_a)].undo.len();
    assert!(undo_len >= 1);
    r2_mb_focus_view(&mut h, &doc_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key_a),
        before_a,
        "one undo restores the source warp destination"
    );
    assert_eq!(
        project_map(&h, &key_b),
        before_b,
        "the same undo removes the return warp from the other map"
    );
}

#[test]
fn r2_mb_picker_cancel_and_only_this_warp_options() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-picker-options") else {
        eprintln!("skipping r2 picker options test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_a = DocKey::Map(key_a.clone());
    let key_b = create_small_map(&mut h, &base_doc, 8, 8);
    r2_mb_activate(&mut h, &doc_a);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let warp = r2_mb_warp_record(&schema, &warp_def.key, (1, 1), &key_b, (3, 3), 1, 0);
    r2_mb_apply(
        &mut h,
        &doc_a,
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 1,
            y: 1,
            old: Vec::new(),
            new: vec![(0, warp)],
        },
    );
    send_tool(&mut h, &doc_a, Tool::Select);
    let (warp_point, _) = center_tile(&mut h, &doc_a, (1, 1));
    h.click(warp_point);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc_a).edit.editing.is_some());
    let before_a = project_map(&h, &key_a);
    let before_b = project_map(&h, &key_b);

    // Cancel writes neither the source destination change nor a return warp.
    let form = r2_mb_pick_warp_destination(&mut h, (4, 4));
    r2_mb_click_form_button(&mut h, form, "Cancel");
    assert!(h.app().pending_return_warp.is_none());
    assert_eq!(
        project_map(&h, &key_a),
        before_a,
        "Cancel leaves the warp alone"
    );
    assert_eq!(
        project_map(&h, &key_b),
        before_b,
        "Cancel creates no return warp"
    );

    // Only This Warp changes the source destination and skips the return warp.
    let form = r2_mb_pick_warp_destination(&mut h, (4, 4));
    r2_mb_click_form_button(&mut h, form, "Only This Warp");
    let after_a = project_map(&h, &key_a);
    let changed = &entity_layer_records(&after_a, &warp_def.key)[0];
    assert_eq!(
        crate::map_edit::record_value_path(changed, "to.x"),
        Some(&Value::Int(4)),
        "Only This Warp applies the picked destination"
    );
    assert_eq!(
        crate::map_edit::record_value_path(changed, "to.y"),
        Some(&Value::Int(4))
    );
    assert_eq!(
        project_map(&h, &key_b),
        before_b,
        "Only This Warp creates no return warp"
    );
    let editing_dest = map_doc_at(&h, &doc_a)
        .edit
        .editing
        .as_ref()
        .and_then(|editing| editing.stamp.selected_record())
        .and_then(|record| crate::map_edit::record_value_path(record, "to.x"))
        .cloned();
    assert_eq!(
        editing_dest,
        Some(Value::Int(4)),
        "the editing form follows the applied destination"
    );
    // Undo restores the source destination in one step.
    r2_mb_focus_view(&mut h, &doc_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_map(&h, &key_a), before_a);
    let synced_dest = map_doc_at(&h, &doc_a)
        .edit
        .editing
        .as_ref()
        .and_then(|editing| editing.stamp.selected_record())
        .and_then(|record| crate::map_edit::record_value_path(record, "to.x"))
        .cloned();
    assert_eq!(
        synced_dest,
        Some(Value::Int(3)),
        "the editing form follows undo"
    );
}

// ---------------------------------------------------------------------------
// r2-mapbuild review fixes: multi-entity edits, coalescing, return offsets
// ---------------------------------------------------------------------------

#[test]
fn r2_mb_editing_second_entity_on_a_tile_preserves_the_first() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-multi-entity-edit") else {
        eprintln!("skipping multi-entity edit test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let sign_def = entity_layer_by_role(&schema, "sign").unwrap().clone();
    let make_sign = |title: &str| {
        let mut record = map_model::entity_record(&schema, &sign_def.key, &[]);
        map_model::set_entity_coord(&sign_def, &mut record, 2, 2);
        record.insert("string_data".into(), Value::Str(format!("{title}Message")));
        record.insert(
            "title_length".into(),
            Value::Int(i64::try_from(title.chars().count()).unwrap_or(0)),
        );
        record
    };
    r2_mb_apply(
        &mut h,
        &doc,
        Command::SetMapEntities {
            key: key.clone(),
            layer: sign_def.key.clone(),
            x: 2,
            y: 2,
            old: Vec::new(),
            new: vec![(0, make_sign("First")), (1, make_sign("Second"))],
        },
    );
    center_tile(&mut h, &doc, (2, 2));
    send_tool(&mut h, &doc, Tool::Select);
    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.click(point);
    let _ = h.render();
    assert_eq!(h.app().map_edit_choices.len(), 2, "both signs are offered");
    h.send(Msg::Map(MapMsg::PickActivation(1)));
    let _ = h.render();
    let selected = map_doc_at(&h, &doc)
        .edit
        .editing
        .as_ref()
        .expect("second sign editing");
    assert_eq!(selected.stamp.selected, 1);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampSignTitle {
            layer: sign_def.key.clone(),
            text: "Edited".into(),
        },
    );
    let edited = project_map(&h, &key);
    let records = map_model::entity_cell_records(&edited, &sign_def, 2, 2);
    assert_eq!(records.len(), 2, "editing one sign keeps its neighbour");
    let titles: Vec<String> = records
        .iter()
        .map(|record| map_model::sign_text(record).title)
        .collect();
    assert_eq!(titles, vec!["First".to_owned(), "Edited".to_owned()]);
    r2_mb_focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored = project_map(&h, &key);
    let titles: Vec<String> = map_model::entity_cell_records(&restored, &sign_def, 2, 2)
        .iter()
        .map(|record| map_model::sign_text(record).title)
        .collect();
    assert_eq!(titles, vec!["First".to_owned(), "Second".to_owned()]);
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Undid: Edit sign"),
        "editing a sign names the undo entry"
    );
}

#[test]
fn r2_mb_sign_title_typing_coalesces_and_keeps_focus_and_ctrl_a_selects_text() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-sign-typing") else {
        eprintln!("skipping sign typing test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let sign_def = entity_layer_by_role(&schema, "sign").unwrap().clone();
    let mut sign = map_model::entity_record(&schema, &sign_def.key, &[]);
    map_model::set_entity_coord(&sign_def, &mut sign, 2, 2);
    sign.insert("string_data".into(), Value::Str("OldMessage".into()));
    sign.insert("title_length".into(), Value::Int(3));
    r2_mb_apply(
        &mut h,
        &doc,
        Command::SetMapEntities {
            key: key.clone(),
            layer: sign_def.key.clone(),
            x: 2,
            y: 2,
            old: Vec::new(),
            new: vec![(0, sign)],
        },
    );
    center_tile(&mut h, &doc, (2, 2));
    send_tool(&mut h, &doc, Tool::Select);
    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.click(point);
    let _ = h.render();
    let title = h
        .find::<bevel::Edit<Msg>>("Title")
        .expect("sign Title edit");
    h.focus_widget(title);
    let _ = h.render();
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.cursor();
    h.press_key(BevelKey::Char('a'), Modifiers::CTRL);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(crate::map_edit::select::Selection::single((2, 2))),
        "Ctrl+A in the title text does not select the whole map"
    );
    h.type_text("Hello");
    let _ = h.render();
    assert_eq!(
        h.ui()[title].text(),
        "Hello",
        "Ctrl+A selected the title text before typing"
    );
    assert!(h.has_focus(title), "the title keeps focus while typing");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.cursor(),
        undo_before + 1,
        "typing Hello is one coalesced undo step"
    );
    let map = project_map(&h, &key);
    let record = &map_model::entity_cell_records(&map, &sign_def, 2, 2)[0];
    assert_eq!(map_model::sign_text(record).title, "Hello");
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let map = project_map(&h, &key);
    let record = &map_model::entity_cell_records(&map, &sign_def, 2, 2)[0];
    assert_eq!(
        map_model::sign_text(record).title,
        "Old",
        "one undo restores the title before the typing burst"
    );
    let restored_title = h
        .find::<bevel::Edit<Msg>>("Title")
        .expect("sign Title edit after undo");
    assert_eq!(h.ui()[restored_title].text(), "Old");
    let status = h.app().status;
    assert_eq!(h.ui()[status].text(0), Some("Undid: Edit sign"));
}

#[test]
fn r2_mb_return_warp_offset_prefers_standable_landing_and_empty_return_tile() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-return-offset") else {
        eprintln!("skipping return offset test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_a = DocKey::Map(key_a.clone());
    let key_b = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_b = DocKey::Map(key_b.clone());
    r2_mb_activate(&mut h, &doc_a);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let sign_def = entity_layer_by_role(&schema, "sign").unwrap().clone();
    let grid_key = schema.map.as_ref().unwrap().grid_layers[0].key.clone();
    let source_warp = r2_mb_warp_record(&schema, &warp_def.key, (2, 2), &key_b, (3, 3), 1, 0);
    let blocker_warp = r2_mb_warp_record(&schema, &warp_def.key, (2, 1), &key_b, (4, 4), 1, 0);
    let mut sign = map_model::entity_record(&schema, &sign_def.key, &[]);
    map_model::set_entity_coord(&sign_def, &mut sign, 4, 3);
    sign.insert("string_data".into(), Value::Str("Blocked".into()));
    sign.insert("title_length".into(), Value::Int(7));
    let commands = vec![
        Command::SetMapGridTile {
            key: key_a.clone(),
            layer: grid_key.clone(),
            x: 2,
            y: 3,
            old: None,
            new: Some(Value::Enum("wall".into())),
        },
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 2,
            y: 2,
            old: Vec::new(),
            new: vec![(0, source_warp)],
        },
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 2,
            y: 1,
            old: Vec::new(),
            new: vec![(0, blocker_warp)],
        },
        Command::SetMapEntities {
            key: key_b.clone(),
            layer: sign_def.key.clone(),
            x: 4,
            y: 3,
            old: Vec::new(),
            new: vec![(0, sign)],
        },
    ];
    let _ = doc_b;
    r2_mb_apply(&mut h, &doc_a, Command::Composite(commands));
    h.send(Msg::Map(MapMsg::CreateReturnWarp {
        doc: doc_a.clone(),
        tile: (2, 2),
    }));
    let _ = h.render();
    let returned = project_map(&h, &key_b);
    let back = map_model::entity_layer_records(&returned, &warp_def.key)
        .iter()
        .find(|record| map_model::entity_coord(&warp_def.fields, record) == Some((2, 3)))
        .expect("the offset skips the wall, occupied return tile and source warp");
    assert_eq!(
        crate::map_edit::record_value_path(back, "to.map"),
        Some(&Value::Ref(RefValue::Key(key_a.clone())))
    );
    assert_eq!(
        crate::map_edit::record_value_path(back, "to.x"),
        Some(&Value::Int(1))
    );
    assert_eq!(
        crate::map_edit::record_value_path(back, "to.y"),
        Some(&Value::Int(2))
    );
}

#[test]
fn r2_mb_picker_does_not_ask_when_a_return_warp_already_lands_near_source() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-existing-return") else {
        eprintln!("skipping existing return warp test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_a = DocKey::Map(key_a.clone());
    let key_b = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_b = DocKey::Map(key_b.clone());
    r2_mb_activate(&mut h, &doc_a);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let source_warp = r2_mb_warp_record(&schema, &warp_def.key, (1, 1), &key_b, (3, 3), 1, 0);
    let existing_back = r2_mb_warp_record(&schema, &warp_def.key, (4, 3), &key_a, (2, 1), 1, 0);
    r2_mb_apply(
        &mut h,
        &doc_a,
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 1,
            y: 1,
            old: Vec::new(),
            new: vec![(0, source_warp)],
        },
    );
    r2_mb_apply(
        &mut h,
        &doc_b,
        Command::SetMapEntities {
            key: key_b.clone(),
            layer: warp_def.key.clone(),
            x: 4,
            y: 3,
            old: Vec::new(),
            new: vec![(0, existing_back)],
        },
    );
    let _ = doc_b;
    send_tool(&mut h, &doc_a, Tool::Select);
    let (point, _) = center_tile(&mut h, &doc_a, (1, 1));
    h.click(point);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc_a).edit.editing.is_some());
    let pick_button = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette.stamp_coord_pick.expect("coord pick button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some((4, 4)),
    }));
    let _ = h.render();
    let click_point = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point((4, 4));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(click_point);
    let _ = h.render();
    assert!(
        h.app().pending_return_warp.is_none(),
        "an existing return warp near the source skips the question"
    );
    let after_a = project_map(&h, &key_a);
    let changed = &map_model::entity_layer_records(&after_a, &warp_def.key)[0];
    assert_eq!(
        crate::map_edit::record_value_path(changed, "to.x"),
        Some(&Value::Int(4))
    );
    assert_eq!(
        crate::map_edit::record_value_path(changed, "to.y"),
        Some(&Value::Int(4))
    );
    let after_b = project_map(&h, &key_b);
    assert_eq!(
        map_model::entity_layer_records(&after_b, &warp_def.key).len(),
        1,
        "no duplicate return warp is created"
    );
    r2_mb_focus_view(&mut h, &doc_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored_a = project_map(&h, &key_a);
    let restored = &map_model::entity_layer_records(&restored_a, &warp_def.key)[0];
    assert_eq!(
        crate::map_edit::record_value_path(restored, "to.x"),
        Some(&Value::Int(3))
    );
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Undid: Edit warp"),
        "a source warp edit uses the plain entity name in its undo label"
    );
}

// ---------------------------------------------------------------------------
// r2-mapbuild review screenshots (1024x768 and 1920x1080)
// ---------------------------------------------------------------------------

fn r2_mb_shot_fixture(
    width: u32,
    height: u32,
    label: &str,
) -> Option<(TempDir, TestHooks, Harness<App>, Project)> {
    let server = eostudio_testdata::server()?;
    let client_dir = eostudio_testdata::client()?;
    let temp = TempDir::new(label);
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create screenshot config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
    }
    let form = h.app().form;
    h.ui().set_form_size(form, width as i32, height as i32);
    let _ = h.render();
    Some((temp, hooks, h, project))
}

#[test]
#[ignore = "r2-mapbuild review screenshots; writes r2-mapbuild-*.png to target/review"]
fn r2_mapbuild_review_screenshots() {
    for (width, height, suffix) in [(1024u32, 768u32, "1024"), (1920, 1080, "1080")] {
        let Some((_temp, _hooks, mut h, project)) =
            r2_mb_shot_fixture(width, height, &format!("r2-mapbuild-shots-{suffix}"))
        else {
            eprintln!("skipping r2_mapbuild_review_screenshots: test data missing");
            return;
        };
        let schema = project.map_schema().unwrap().clone();
        let map_key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .expect("a map");
        let doc = m47_v1_open_map(&mut h, &map_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let map_dir = project.map_documents.get(&map_key).unwrap();
        let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
        let sign_def = entity_layer_by_role(&schema, "sign").unwrap().clone();
        let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
        let view = map_doc_at(&h, &doc);
        let center = view.center;
        let tile = (center.0 - 6..=center.0 + 6)
            .flat_map(|x| (center.1 - 6..=center.1 + 6).map(move |y| (x, y)))
            .filter(|tile| {
                schema
                    .map
                    .as_ref()
                    .unwrap()
                    .entity_layers
                    .iter()
                    .all(|layer| {
                        map_model::entity_cell_records(map_dir, layer, tile.0, tile.1).is_empty()
                    })
            })
            .find(|tile| map_model::graphic_cell(map_dir, &ground_key, tile.0, tile.1).is_some())
            .unwrap_or(center);
        let make_sign = |title: &str, message: &str| {
            let mut record = map_model::entity_record(&schema, &sign_def.key, &[]);
            map_model::set_entity_coord(&sign_def, &mut record, tile.0, tile.1);
            record.insert(
                "string_data".into(),
                Value::Str(format!("{title}{message}")),
            );
            record.insert(
                "title_length".into(),
                Value::Int(i64::try_from(title.chars().count()).unwrap_or(0)),
            );
            record
        };
        let sign = make_sign("Welcome", "Welcome to the town.");
        r2_mb_apply(
            &mut h,
            &doc,
            Command::SetMapEntities {
                key: map_key.clone(),
                layer: sign_def.key.clone(),
                x: tile.0,
                y: tile.1,
                old: Vec::new(),
                new: vec![(0, sign.clone())],
            },
        );
        center_tile(&mut h, &doc, tile);
        send_tool(&mut h, &doc, Tool::Select);
        let (point, _) = center_tile(&mut h, &doc, tile);
        h.click(point);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-mapbuild-edit-sign-{suffix}.png"));

        // Chooser with two signs on the same tile.
        r2_mb_apply(
            &mut h,
            &doc,
            Command::SetMapEntities {
                key: map_key.clone(),
                layer: sign_def.key.clone(),
                x: tile.0,
                y: tile.1,
                old: vec![(0, sign)],
                new: vec![
                    (0, make_sign("Welcome", "Welcome to the town.")),
                    (1, make_sign("Notice", "Second sign on this tile.")),
                ],
            },
        );
        let (point, _) = center_tile(&mut h, &doc, tile);
        h.click(point);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-mapbuild-chooser-{suffix}.png"));
        h.send(Msg::Map(MapMsg::PickCancel));
        let _ = h.render();

        // Return warp question: block every return candidate on the destination.
        let dest_key = project
            .map_documents
            .keys()
            .find(|key| **key != map_key)
            .cloned()
            .expect("a second map");
        let dest_doc = m47_v1_open_map(&mut h, &dest_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        let dest_center = map_doc_at(&h, &dest_doc).center;
        let mut dest_signs = Vec::new();
        for (index, (dx, dy)) in [(0, 1), (1, 0), (0, -1), (-1, 0)].into_iter().enumerate() {
            let mut record = map_model::entity_record(&schema, &sign_def.key, &[]);
            map_model::set_entity_coord(
                &sign_def,
                &mut record,
                dest_center.0 + dx,
                dest_center.1 + dy,
            );
            record.insert("string_data".into(), Value::Str(format!("Blocked{index}")));
            record.insert("title_length".into(), Value::Int(7));
            dest_signs.push(Command::SetMapEntities {
                key: dest_key.clone(),
                layer: sign_def.key.clone(),
                x: dest_center.0 + dx,
                y: dest_center.1 + dy,
                old: Vec::new(),
                new: vec![(0, record)],
            });
        }
        r2_mb_apply(&mut h, &dest_doc, Command::Composite(dest_signs));
        r2_mb_activate(&mut h, &doc);
        let warp = r2_mb_warp_record(&schema, &warp_def.key, tile, &dest_key, dest_center, 0, 0);
        r2_mb_apply(
            &mut h,
            &doc,
            Command::SetMapEntities {
                key: map_key.clone(),
                layer: warp_def.key.clone(),
                x: tile.0,
                y: tile.1,
                old: Vec::new(),
                new: vec![(0, warp)],
            },
        );
        h.send(Msg::Map(MapMsg::CreateReturnWarp {
            doc: doc.clone(),
            tile,
        }));
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-mapbuild-return-warp-{suffix}.png"));
        h.send(Msg::Map(MapMsg::ReturnWarpResult {
            result: bevel::ModalResult::Cancel,
        }));
        let _ = h.render();

        // Leads Here: the destination map has the warp lead from this map.
        let dest_doc = m47_v1_open_map(&mut h, &dest_key);
        let _ = h.render();
        let props_panel = h
            .app()
            .properties_dock
            .as_ref()
            .expect("Properties dock")
            .panel;
        h.ui().activate_panel(props_panel);
        let _ = h.render();
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r2-mapbuild-leads-here-{suffix}.png"));

        // Empty Entity List for a newly created empty map.
        r2_mb_activate(&mut h, &doc);
        let empty_key = create_small_map(&mut h, &doc, 6, 6);
        let empty_doc = DocKey::Map(empty_key);
        let _ = h.render();
        let entity_panel = h
            .app()
            .entity_list_dock
            .as_ref()
            .expect("Entity List dock")
            .panel;
        h.ui().activate_panel(entity_panel);
        let _ = h.render();
        let _ = h.render();
        let empty_label = h
            .app()
            .entity_list_dock
            .as_ref()
            .expect("Entity List dock")
            .empty;
        let empty_caption = h.ui()[empty_label].caption().to_owned();
        let empty_visible = h.ui()[empty_label].is_visible();
        let empty_rect = h.widget_rect(empty_label);
        assert_eq!(empty_caption, "This map has no entities");
        assert!(empty_visible);
        assert!(empty_rect.is_some_and(|rect| rect.width > 0 && rect.height > 0));
        save_app_screenshot(
            &mut h,
            &format!("r2-mapbuild-empty-entity-list-{suffix}.png"),
        );
        let _ = dest_doc;
        let _ = empty_doc;

        // Move in progress: selection with a live paste preview of its contents.
        r2_mb_activate(&mut h, &doc);
        center_tile(&mut h, &doc, tile);
        send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
        send_tool(&mut h, &doc, Tool::Select);
        drag_tiles_for_shot(
            &mut h,
            &doc,
            (tile.0 - 1, tile.1 - 1),
            (tile.0 + 1, tile.1 + 1),
        );
        let (from, _) = m47_v1_map_tile_point(&h, &doc, tile).expect("tile visible");
        let (to, _) =
            m47_v1_map_tile_point(&h, &doc, (tile.0 + 2, tile.1 + 2)).expect("target visible");
        h.pointer_move(from);
        h.mouse_button(MouseButton::Left, true);
        h.pointer_move(to);
        let _ = h.render();
        save_app_screenshot(
            &mut h,
            &format!("r2-mapbuild-move-in-progress-{suffix}.png"),
        );
        h.press_key(BevelKey::Escape, Modifiers::NONE);
        let _ = h.render();
        h.mouse_button(MouseButton::Left, false);
        let _ = h.render();

        // Real room with walls, mirrored top-bottom: before and after.
        let (down_wall, right_wall) =
            crate::map_edit::mirror::wall_layers(&schema).expect("wall layers");
        let width_tiles = map_model::map_width(map_dir, &schema);
        let height_tiles = map_model::map_height(map_dir, &schema);
        let mut wall_tiles = Vec::new();
        for y in 0..=height_tiles {
            for x in 0..=width_tiles {
                let has = [&down_wall, &right_wall].into_iter().any(|layer| {
                    map_model::graphic_cell(map_dir, layer.as_str(), x, y)
                        .is_some_and(|value| value > 0)
                });
                if has {
                    wall_tiles.push((x, y));
                }
            }
        }
        let room_center = wall_tiles
            .iter()
            .max_by_key(|tile| {
                wall_tiles
                    .iter()
                    .filter(|other| (other.0 - tile.0).abs() <= 6 && (other.1 - tile.1).abs() <= 5)
                    .count()
            })
            .copied()
            .unwrap_or(center);
        let room = crate::map_edit::select::Selection {
            x0: (room_center.0 - 3).clamp(0, width_tiles),
            y0: (room_center.1 - 2).clamp(0, height_tiles),
            x1: (room_center.0 + 3).clamp(0, width_tiles),
            y1: (room_center.1 + 2).clamp(0, height_tiles),
        };
        center_tile(
            &mut h,
            &doc,
            ((room.x0 + room.x1) / 2, (room.y0 + room.y1) / 2),
        );
        send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
        drag_tiles_for_shot(&mut h, &doc, (room.x0, room.y0), (room.x1, room.y1));
        let _ = h.render();
        save_app_screenshot(
            &mut h,
            &format!("r2-mapbuild-mirror-room-before-{suffix}.png"),
        );
        send_edit(&mut h, &doc, MapEditMsg::MirrorTopBottom);
        let _ = h.render();
        save_app_screenshot(
            &mut h,
            &format!("r2-mapbuild-mirror-room-after-{suffix}.png"),
        );
    }
}

fn drag_tiles_for_shot(h: &mut Harness<App>, doc: &DocKey, from: (i32, i32), to: (i32, i32)) {
    let mid = ((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(mid),
    }));
    let _ = h.render();
    let (p1, _) = m47_v1_map_tile_point(h, doc, from).expect("from visible");
    let (p2, _) = m47_v1_map_tile_point(h, doc, to).expect("to visible");
    h.pointer_move(p1);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(p2);
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
}

#[test]
fn r2_mb_multiple_warps_edit_chosen_record_and_find_the_valid_warp() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-multi-warp") else {
        eprintln!("skipping multiple warps test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_a = DocKey::Map(key_a.clone());
    let key_b = create_small_map(&mut h, &base_doc, 8, 8);
    let doc_b = DocKey::Map(key_b.clone());
    r2_mb_activate(&mut h, &doc_a);
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let warp_def = entity_layer_by_role(&schema, "warp").unwrap().clone();
    let missing = Key::new("missing_map").unwrap();
    let invalid = r2_mb_warp_record(&schema, &warp_def.key, (2, 2), &missing, (0, 0), 0, 0);
    let valid = r2_mb_warp_record(&schema, &warp_def.key, (2, 2), &key_b, (3, 3), 1, 0);
    r2_mb_apply(
        &mut h,
        &doc_a,
        Command::SetMapEntities {
            key: key_a.clone(),
            layer: warp_def.key.clone(),
            x: 2,
            y: 2,
            old: Vec::new(),
            new: vec![(0, invalid), (1, valid)],
        },
    );
    // Context return warp skips the first invalid record and uses the valid one.
    h.send(Msg::Map(MapMsg::CreateReturnWarp {
        doc: doc_a.clone(),
        tile: (2, 2),
    }));
    let _ = h.render();
    let b_map = project_map(&h, &key_b);
    assert_eq!(
        map_model::entity_layer_records(&b_map, &warp_def.key).len(),
        1,
        "warp_at finds the valid second warp record"
    );
    r2_mb_focus_view(&mut h, &doc_a);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert!(map_model::entity_layer_records(&project_map(&h, &key_b), &warp_def.key).is_empty());

    // Choosing the second warp and picking a new destination updates only it,
    // keeping its neighbour intact.
    send_tool(&mut h, &doc_a, Tool::Select);
    let (point, _) = center_tile(&mut h, &doc_a, (2, 2));
    h.click(point);
    let _ = h.render();
    assert_eq!(h.app().map_edit_choices.len(), 2);
    h.send(Msg::Map(MapMsg::PickActivation(1)));
    let _ = h.render();
    let form = r2_mb_pick_warp_destination(&mut h, (5, 5));
    r2_mb_click_form_button(&mut h, form, "Only This Warp");
    let a_map = project_map(&h, &key_a);
    let records = map_model::entity_cell_records(&a_map, &warp_def, 2, 2);
    assert_eq!(records.len(), 2, "the neighbouring warp is kept");
    assert_eq!(
        crate::map_edit::record_value_path(&records[0], "to.map"),
        Some(&Value::Ref(RefValue::Key(missing))),
        "the first warp is untouched"
    );
    assert_eq!(
        crate::map_edit::record_value_path(&records[1], "to.map"),
        Some(&Value::Ref(RefValue::Key(key_b.clone())))
    );
    assert_eq!(
        crate::map_edit::record_value_path(&records[1], "to.x"),
        Some(&Value::Int(5))
    );
    assert_eq!(
        crate::map_edit::record_value_path(&records[1], "to.y"),
        Some(&Value::Int(5))
    );
    let _ = doc_b;
}
