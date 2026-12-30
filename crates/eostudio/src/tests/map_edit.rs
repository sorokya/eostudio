use super::harness::*;
use crate::map_edit::{MapEditMsg, layers::LayerId, palette, preview, tools::Tool};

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

fn set_relog(h: &mut Harness<App>, doc: &DocKey, x: i32, y: i32) {
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let schema = project.map_schema().expect("maps schema");
    let x_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapRelogX))
        .expect("relog x field")
        .name
        .clone();
    let y_field = schema
        .fields
        .iter()
        .find(|field| field.role(&Role::MapRelogY))
        .expect("relog y field")
        .name
        .clone();
    for (field, value) in [(x_field, x), (y_field, y)] {
        h.send(Msg::Map(MapMsg::HeaderEdit {
            doc: doc.clone(),
            path: edit::FieldPath::new(field),
            value: Value::Int(i64::from(value)),
            coalesce: false,
        }));
        let _ = h.render();
    }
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
    // Entity fill needs a selection; fill only inside it.
    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, (0, 0), (5, 5));
    assert!(map_doc_at(&h, &doc).edit.selection.is_some());
    send_tool(&mut h, &doc, Tool::Fill);
    click_tile(&mut h, &doc, (0, 0));
    let map = project_map(&h, &small_key);
    let layer_def = schema.entity_layer(&npc_layer).expect("layer");
    assert!(
        !map_model::entity_cell_records(&map, layer_def, 5, 5).is_empty(),
        "entity fill covers the selected bounds"
    );
    assert!(
        map_model::entity_cell_records(&map, layer_def, 6, 6).is_empty(),
        "entity fill stays inside the selection"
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
        "default center plus four toggled cells"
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
        "unselected neighbor untouched"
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
    // Plain two-finger scroll zooms the map, with the same sign as master:
    // positive y (away from the user) zooms out, negative y zooms in.
    let tile_before_zoom = map_doc_at(&h, &doc).tile_at_point(local);
    h.wheel_pixels(point, 4.0, 10.0);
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
        tile_before_zoom,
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
        tile_before_zoom,
        "gentle inward swipe zooms around the pointer"
    );
    h.wheel_pixels(point, 0.0, 15.0);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        100,
        "one notch-equivalent back out"
    );
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Started);
    for _ in 0..4 {
        h.pinch(point, 0.05);
    }
    h.pinch_gesture(point, 0.0, bevel::GesturePhase::Ended);
    assert_eq!(
        map_doc_at(&h, &doc).zoom,
        125,
        "small pinches accumulate into one step"
    );
    assert_eq!(
        map_doc_at(&h, &doc).tile_at_point(local),
        tile_before_zoom,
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
        assert!(palette.list.is_none(), "no labeled list view");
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
    assert_eq!(h.ui()[pick_button].caption(), "Pick Landing Tile\u{2026}");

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
    assert_eq!(time_field.hints.unit.as_deref(), Some("periods × 78 s"));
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
    let rows = crate::map_edit::entity_list::collect_entities(&project, &map_key, &map, &schema);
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
    reveal_palette_label(&mut h, scroll, "periods × 78 s");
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
            "periods × 78 s",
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
        "Behavior:",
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
            .expect("behavior combo")
    };
    h.focus_widget(behaviour_combo);
    let _ = h.render();
    let (title, body) = fb2_palette_help(&mut h);
    assert_eq!(title, "Behavior", "help strip updates on focus");
    assert!(body.contains("Static"), "behavior help: {body}");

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
        &town_key,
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
            h.ui()[host].is_panel_active(crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID),
            Some(true),
            "selecting an Entity List row keeps the list visible and focused"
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
        h.ui()[host].is_panel_active(crate::map_edit::entity_list::ENTITY_LIST_PANEL_ID),
        Some(true),
        "selecting an Entity List row keeps the Entity List active"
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
    let hint = status_message_text(&mut h);
    assert!(
        hint.starts_with("Blank — no ground; overrides the fill tile") && hint.contains("used"),
        "the first palette cell hovers as Blank with its usage: {hint:?}"
    );
    assert_eq!(
        h.ui()[canvas].hint_text(),
        "",
        "the palette canvas shows no tooltip"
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
    assert!(
        !status_message_text(&mut h).starts_with("Blank — no ground; overrides the fill tile"),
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
        assert_eq!(map_doc.center, snapshot.1, "center preserved");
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
        assert_eq!(map_doc.center, snapshot.1, "center preserved across rename");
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
    let open = h.app().open.as_ref().expect("project");
    let plan = edit::plan_map_resize(
        &open.project,
        &open.refs,
        &map_key,
        new_width,
        new_height,
        edit::MapResizeAnchor::TopLeft,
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
        h.press_key(InputKey::Char('z'), command_modifiers());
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
        let marker_count = |h: &mut Harness<App>, doc: &DocKey| {
            let viewport = map_doc_at(h, doc).viewport;
            h.ui()[viewport]
                .renderer()
                .scene()
                .sprites
                .iter()
                .filter(|sprite| match role {
                    "warp" => {
                        sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                            && (eostudio_render::map::WARP_LOCAL_MARKER
                                ..=eostudio_render::map::WARP_INVALID_MARKER)
                                .contains(&sprite.src.id)
                    }
                    _ => sprite.src == eostudio_render::EditorOverlayKind::Sign.marker_ref(),
                })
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
    // A fresh picker for another map-less stamp starts on this map again.
    h.click_widget(pick_button);
    let _ = h.render();
    assert_eq!(
        h.app()
            .coord_picker
            .as_ref()
            .map(|picker| picker.map_key.clone()),
        Some(key_a.clone()),
        "the picker starts on this map"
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
    assert_eq!(records.len(), 2, "editing one sign keeps its neighbor");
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
    h.press_key(BevelKey::Char('a'), command_modifiers());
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
    assert_eq!(records.len(), 2, "the neighboring warp is kept");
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

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_paint_drag_segment_on_largest_map() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("perf-paint-drag") else {
        eprintln!("skipping perf_map_paint_drag_segment_on_largest_map: test data missing");
        return;
    };
    let _ = base_map;
    let form = h.app().form;
    h.ui().set_form_size(form, 1920, 1080);
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open project").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let largest = project
        .map_documents
        .iter()
        .max_by_key(|(_, map)| {
            let w = map_model::map_width(map, &schema) + 1;
            let h = map_model::map_height(map, &schema) + 1;
            (w.saturating_mul(h), w.max(h))
        })
        .map(|(key, _)| key.clone())
        .expect("a map");
    let doc = m47_v1_open_map(&mut h, &largest);
    let _ = h.render();
    let map = project_map(&h, &largest);
    let width = map_model::map_width(&map, &schema);
    let height = map_model::map_height(&map, &schema);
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
    let mut results = Vec::new();
    for (label, overlay, row_offset) in [("overlay off", false, 0), ("overlay on", true, 3)] {
        if overlay {
            h.send(Msg::View(ViewMsg::ToggleMapWalkability));
            let _ = h.render();
            assert!(
                map_doc_at(&h, &doc).show_walkability,
                "walkability overlay is on for the second drag measurement"
            );
        } else {
            assert!(!map_doc_at(&h, &doc).show_walkability);
        }
        // Centre the view somewhere inside the largest map and drag across visible tiles.
        let start = ((width / 2).max(6), (height / 2).max(6) + row_offset);
        center_tile(&mut h, &doc, start);
        let points: Vec<Point> = (0..10)
            .map(|step| {
                let tile = (start.0 + step, start.1);
                let map_doc = map_doc_at(&h, &doc);
                let rect = h.widget_rect(map_doc.viewport).expect("viewport");
                let (sx, sy) = map_doc.tile_screen_point(tile);
                Point::new(rect.x + sx, rect.y + sy)
            })
            .collect();
        h.pointer_move(points[0]);
        let _ = h.render();
        h.pointer_down();
        let _ = h.render();
        let mut msg_ms = Vec::new();
        let mut render_ms = Vec::new();
        for point in &points[1..] {
            let started = Instant::now();
            h.pointer_move(*point);
            msg_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            let started = Instant::now();
            let _ = h.render();
            render_ms.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let started = Instant::now();
        h.pointer_up();
        let _ = h.render();
        let up_ms = started.elapsed().as_secs_f64() * 1000.0;
        let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len().max(1) as f64;
        let median = |values: &[f64]| {
            let mut sorted = values.to_vec();
            sorted.sort_by(f64::total_cmp);
            sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
        };
        let msg_avg = avg(&msg_ms);
        let msg_median = median(&msg_ms);
        let msg_max = msg_ms.iter().copied().fold(0.0f64, f64::max);
        let render_avg = avg(&render_ms);
        let render_median = median(&render_ms);
        let render_max = render_ms.iter().copied().fold(0.0f64, f64::max);
        let total_avg = msg_avg + render_avg;
        eprintln!(
            "perf map paint drag segment ({label}) on largest map {largest} ({width}x{height}): msg avg {msg_avg:.3} / median {msg_median:.3} / max {msg_max:.3} ms, render avg {render_avg:.3} / median {render_median:.3} / max {render_max:.3} ms, total avg {total_avg:.3} ms, up {up_ms:.3} ms"
        );
        results.push((label, msg_median));
    }
    // Budget the median segment so a one-off OS scheduler stall does not
    // fail the release perf run; the summary prints average and max too.
    for (label, msg_median) in results {
        perf_budget(
            &format!("map paint drag segment ({label})"),
            msg_median,
            8.0,
            true,
        );
    }
}

#[test]
fn r2_mappaint_shift_click_draws_line_with_shape_preview_and_one_undo() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-line") else {
        eprintln!("skipping r2 line test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    // Make the brush two cells wide: the line must stamp this shape too.
    send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx: 1, dy: 0 });
    send_tool(&mut h, &doc, Tool::Brush);
    let (p1, _) = center_tile(&mut h, &doc, (1, 1));
    h.click(p1);
    let _ = h.render();
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), "ground", 1, 1),
        Some(7)
    );
    let undo_after_first = h.app().documents[doc_index(&h, &doc)].undo.len();

    // Shift+hover previews the line from the last painted tile with the shape.
    let (p4, _) = m47_v1_map_tile_point(&h, &doc, (4, 1)).expect("visible line end");
    h.hold_shift(true);
    h.pointer_move(p4);
    let _ = h.render();
    let map = project_map(&h, &key);
    let edit = &map_doc_at(&h, &doc).edit;
    assert!(edit.shift_held, "viewport received Shift");
    assert_eq!(edit.last_painted_tile, Some((1, 1)));
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        edit,
        Some((4, 1)),
        true,
        true,
        160,
    )
    .expect("line preview");
    let tiles: Vec<(i32, i32)> = preview.graphics.iter().map(|cell| cell.tile).collect();
    assert_eq!(
        tiles.len(),
        5,
        "line from (1,1) to (4,1) with a 2-cell brush shape previews 5 cells: {tiles:?}"
    );
    for tile in [(2, 1), (3, 1), (4, 1), (5, 1)] {
        assert!(
            tiles.contains(&tile),
            "line preview includes {tile:?}: {tiles:?}"
        );
    }

    // Shift+click paints the whole line as one undo step.
    h.click(p4);
    h.hold_shift(false);
    let _ = h.render();
    let map = project_map(&h, &key);
    for x in 2..=5 {
        assert_eq!(
            map_model::graphic_cell(&map, "ground", x, 1),
            Some(7),
            "shift-click line painted ({x},1)"
        );
    }
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_after_first + 1,
        "shift-click line is one undo step"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), "ground", 5, 1),
        None,
        "one undo removes the whole line"
    );

    // The Eraser draws the same shape line from the last painted tile.
    send_tool(&mut h, &doc, Tool::Eraser);
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let (p1, _) = m47_v1_map_tile_point(&h, &doc, (1, 1)).expect("start visible");
    h.hold_shift(true);
    h.click(p1);
    h.hold_shift(false);
    let _ = h.render();
    let map = project_map(&h, &key);
    for x in 1..=5 {
        assert_eq!(
            map_model::graphic_cell(&map, "ground", x, 1),
            None,
            "eraser shape line cleared ({x},1)"
        );
    }
}

#[test]
fn r2_mappaint_fill_inside_selection_previews_area_and_entity_fill_needs_selection() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-fill") else {
        eprintln!("skipping r2 fill selection test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 5, 5);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 5,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx: 1, dy: 0 });
    send_tool(&mut h, &doc, Tool::Fill);
    let map = project_map(&h, &key);
    let edit = &map_doc_at(&h, &doc).edit;
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        edit,
        Some((2, 2)),
        true,
        true,
        160,
    )
    .expect("fill preview");
    assert_eq!(
        preview.graphics.len(),
        36,
        "Fill preview shows the whole connected area, not the brush shape"
    );

    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, (1, 1), (3, 3));
    send_tool(&mut h, &doc, Tool::Fill);
    let map = project_map(&h, &key);
    let edit = &map_doc_at(&h, &doc).edit;
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        edit,
        Some((2, 2)),
        true,
        true,
        160,
    )
    .expect("fill selection preview");
    assert_eq!(
        preview.graphics.len(),
        9,
        "Fill preview inside a selection covers only the 3x3 selection"
    );
    click_tile(&mut h, &doc, (2, 2));
    let map = project_map(&h, &key);
    for y in 1..=3 {
        for x in 1..=3 {
            assert_eq!(
                map_model::graphic_cell(&map, "ground", x, y),
                Some(5),
                "fill inside selection painted ({x},{y})"
            );
        }
    }
    assert_eq!(
        map_model::graphic_cell(&map, "ground", 0, 0),
        None,
        "fill inside selection leaves outside cells untouched"
    );
    // Clicking outside the selection explains why nothing happens.
    let (outside_point, _) = center_tile(&mut h, &doc, (4, 4));
    h.click(outside_point);
    let _ = h.render();
    let main_status = h.app().status;
    let message = h.ui()[main_status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("Fill only works inside the selection"),
        "Fill outside the selection shows a status message: {message:?}"
    );
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), "ground", 4, 4),
        None,
        "Fill outside the selection changes nothing"
    );

    // Entity layers require a selection for Fill.
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .clone();
    let npc_key = project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.keys().next().cloned())
        .expect("an NPC");
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key),
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    send_tool(&mut h, &doc, Tool::Fill);
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.pointer_move(point);
    let _ = h.render();
    assert_eq!(h.cursor(), bevel::Cursor::NoDrop);
    let status = map_doc_at(&h, &doc).status;
    let specials = h.ui()[status]
        .text(map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        specials.contains("Select an area"),
        "entity Fill explains it needs a selection: {specials:?}"
    );
    h.click(point);
    let _ = h.render();
    assert!(
        project_map(&h, &key)
            .entity_layers
            .get(&npc_layer.key)
            .is_none_or(Vec::is_empty),
        "entity Fill without a selection changes nothing"
    );
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before,
        "blocked entity Fill adds no undo step"
    );

    // With a selection it fills only that selection.
    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, (1, 1), (3, 3));
    send_tool(&mut h, &doc, Tool::Fill);
    click_tile(&mut h, &doc, (2, 2));
    let map = project_map(&h, &key);
    let layer_def = schema.entity_layer(&npc_layer.key).expect("npc layer");
    assert!(
        !map_model::entity_cell_records(&map, layer_def, 3, 3).is_empty(),
        "entity Fill fills inside the selection"
    );
    assert!(
        map_model::entity_cell_records(&map, layer_def, 0, 0).is_empty(),
        "entity Fill stays inside the selection"
    );
}

#[test]
fn r2_mappaint_random_mix_is_stable_between_preview_and_paint() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-mix") else {
        eprintln!("skipping r2 random mix test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 5,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleGraphicMix {
            layer: "ground".to_owned(),
            graphic: 5,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleGraphicMix {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    assert_eq!(map_doc_at(&h, &doc).edit.graphic_mix("ground"), &[5, 7]);
    send_tool(&mut h, &doc, Tool::Brush);
    let map = project_map(&h, &key);
    let edit = &map_doc_at(&h, &doc).edit;
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        edit,
        Some((2, 2)),
        true,
        true,
        160,
    )
    .expect("mix preview");
    let chosen = preview.graphics[0].graphic;
    assert!(
        chosen == 5 || chosen == 7,
        "preview picked from the mix: {chosen}"
    );
    click_tile(&mut h, &doc, (2, 2));
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), "ground", 2, 2),
        Some(chosen),
        "paint uses the same mix choice as the preview"
    );
    // The same tile keeps its choice between previews.
    let map = project_map(&h, &key);
    let again = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        &map_doc_at(&h, &doc).edit,
        Some((2, 2)),
        true,
        true,
        160,
    )
    .expect("mix preview again");
    assert_eq!(again.graphics[0].graphic, chosen);

    // Fill picks one of the mix entries per tile, previewed before painting.
    send_tool(&mut h, &doc, Tool::Fill);
    let map = project_map(&h, &key);
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        &map_doc_at(&h, &doc).edit,
        Some((4, 4)),
        true,
        true,
        160,
    )
    .expect("mix fill preview");
    let expected: std::collections::HashMap<(i32, i32), i32> = preview
        .graphics
        .iter()
        .map(|cell| (cell.tile, cell.graphic))
        .collect();
    assert!(expected.values().any(|value| *value == 5));
    assert!(expected.values().any(|value| *value == 7));
    click_tile(&mut h, &doc, (4, 4));
    let map = project_map(&h, &key);
    for (tile, value) in expected {
        if tile == (2, 2) {
            continue;
        }
        assert_eq!(
            map_model::graphic_cell(&map, "ground", tile.0, tile.1),
            Some(value),
            "fill painted the previewed mix choice at {tile:?}"
        );
    }
}

#[test]
fn r2_mappaint_palette_ctrl_click_mix_recent_width_hover_uses_and_hint() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-palette") else {
        eprintln!("skipping r2 palette test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let ground = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .cloned()
        .expect("ground layer");
    send_layer(&mut h, &doc, LayerId::Graphic(ground.key.clone()));
    let palette_ui = h.app().palette_dock.as_ref().expect("palette");
    let canvas = palette_ui.canvas.expect("palette canvas");
    assert!(
        !h.ui()[canvas]
            .accessible_description_text()
            .unwrap_or("")
            .contains("paints with it"),
        "palette description does not claim Enter/Space paints: {:?}",
        h.ui()[canvas].accessible_description_text()
    );
    let rect = h.widget_rect(canvas).expect("palette canvas visible");
    let columns = (((rect.width - 2) / 36).max(1)) as usize;
    let cell_point = |index: usize| -> Point {
        let col = index % columns;
        let row = index / columns;
        Point::new(
            rect.x + 1 + col as i32 * 36 + 18,
            rect.y + 1 + row as i32 * 36 + 18,
        )
    };
    let graphics = palette::graphic_palette_graphics(&project, &ground);
    assert!(graphics.len() >= 2);
    // Ground's palette starts with Blank (0), then the real graphics.
    let first = graphics[0];
    let second = graphics[1];
    // Select B, then Ctrl+click A: the first Ctrl+click keeps B.
    h.click(cell_point(2));
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected(&ground.key),
        second
    );
    h.hold(Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    });
    h.click(cell_point(1));
    h.hold(Modifiers::NONE);
    let _ = h.render();
    let expected_mix = [first.min(second), first.max(second)];
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_mix(&ground.key),
        &expected_mix,
        "first Ctrl+click mixes the selected tile with the clicked one"
    );
    // Removing all but one mix entry leaves a plain selection.
    h.hold(Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    });
    h.click(cell_point(2));
    h.hold(Modifiers::NONE);
    let _ = h.render();
    let empty_mix: &[i32] = &[];
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_mix(&ground.key),
        empty_mix,
        "a mix of one is a plain selection, never an active mix"
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected(&ground.key),
        first
    );
    // Add the second tile again, then a plain click leaves the mix.
    h.hold(Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    });
    h.click(cell_point(2));
    h.hold(Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_mix(&ground.key),
        &expected_mix
    );
    h.click(cell_point(1));
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_mix(&ground.key),
        empty_mix
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected(&ground.key),
        first
    );

    // Paint one tile, then check the recent row and hover usage count.
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, (2, 2));
    let palette_ui = h.app().palette_dock.as_ref().expect("palette");
    assert_eq!(
        palette_ui.recent_values().first(),
        Some(&first),
        "painting records the tile in the recent row"
    );
    assert!(
        palette_ui.recent_canvas.is_some(),
        "recent row widget exists"
    );
    let canvas = palette_ui.canvas.expect("canvas");
    let rect = h.widget_rect(canvas).expect("canvas visible");
    let columns = (((rect.width - 2) / 36).max(1)) as usize;
    let index = 1;
    let point = Point::new(
        rect.x + 1 + (index % columns) as i32 * 36 + 18,
        rect.y + 1 + (index / columns) as i32 * 36 + 18,
    );
    h.pointer_move(point);
    let _ = h.render();
    let hint = status_message_text(&mut h);
    assert!(
        hint.contains("used once on this map"),
        "hover hint reports the tile's uses: {hint:?}"
    );
    assert!(
        h.app()
            .palette_dock
            .as_ref()
            .expect("palette")
            .hovered
            .is_some()
    );

    // Full dock width gives more columns / a wider palette canvas.
    let host = h.app().dock;
    let mut layout = h.ui().dock_layout(host).expect("dock layout");
    layout.sizes.right = 420;
    h.ui().apply_dock_layout(host, &layout);
    h.send(Msg::Map(MapMsg::PaletteHint {
        hint: String::new(),
        value: None,
    }));
    let _ = h.render();
    let width = h
        .widget_rect(
            h.app()
                .palette_dock
                .as_ref()
                .expect("palette")
                .canvas
                .expect("canvas"),
        )
        .expect("canvas")
        .width;
    assert!(
        width > 300,
        "widening the dock widens the palette grid instead of leaving empty space: {width}"
    );
}

#[test]
fn r2_mappaint_walkability_overlay_blocked_npcs_blocked_unreachable_legend_and_inbound_warp() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-walk") else {
        eprintln!("skipping r2 walkability test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    set_relog(&mut h, &doc, 1, 0);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let spec_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
        .expect("spec layer");
    let spec_enum = schema.enum_def(&spec_layer.enum_name).expect("spec enum");
    let wall = i32::try_from(spec_enum.value("wall").expect("wall spec")).expect("wall value");
    let npc_boundary = i32::try_from(spec_enum.value("npc_boundary").expect("npc boundary"))
        .expect("npc boundary value");
    send_layer(&mut h, &doc, LayerId::Grid(spec_layer.key.clone()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: wall,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    for y in 0..=6 {
        click_tile(&mut h, &doc, (3, y));
    }
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: npc_boundary,
        },
    );
    click_tile(&mut h, &doc, (4, 2));

    assert!(
        !map_doc_at(&h, &doc).show_walkability,
        "walkability overlay is off by default"
    );
    assert!(!h.app().settings.map_view.show_walkability);
    let toolbar = h.app().toolbar;
    assert!(!h.ui()[toolbar].is_down(crate::shell::toolbar::WALKABILITY));
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    let find = |tile: (i32, i32)| {
        overlay
            .cells
            .iter()
            .find(|(at, _)| *at == tile)
            .map(|(_, kind)| *kind)
    };
    assert_eq!(
        find((3, 0)),
        Some(eostudio_render::map::WalkabilityKind::Blocked)
    );
    assert_eq!(
        find((4, 2)),
        Some(eostudio_render::map::WalkabilityKind::NpcsBlocked)
    );
    assert_eq!(
        find((5, 0)),
        Some(eostudio_render::map::WalkabilityKind::Unreachable)
    );
    assert_eq!(find((1, 0)), None, "relog side is reachable");

    click_toolbar_button(&mut h, crate::shell::toolbar::WALKABILITY);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).show_walkability);
    assert!(h.app().settings.map_view.show_walkability);
    let toolbar = h.app().toolbar;
    assert!(h.ui()[toolbar].is_down(crate::shell::toolbar::WALKABILITY));
    let legend = map_doc_at(&h, &doc)
        .walkability_legend
        .expect("walkability legend");
    assert!(
        h.ui()[legend].is_visible(),
        "legend appears with the overlay"
    );
    assert_eq!(
        h.accessible(legend).expect("legend access").name,
        "Walkability legend"
    );
    let viewport = map_doc_at(&h, &doc).viewport;
    let scene = h.ui()[viewport].renderer().scene();
    for kind in eostudio_render::map::WalkabilityKind::ALL {
        let expected = overlay
            .cells
            .iter()
            .filter(|(_, category)| *category == kind)
            .count();
        let drawn = scene
            .sprites
            .iter()
            .filter(|sprite| sprite.src == kind.marker_ref())
            .count();
        assert_eq!(
            drawn, expected,
            "{kind:?} tint sprites match computed cells"
        );
    }

    // A warp on another map landing in the walled-off area makes it reachable.
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let other_key = create_small_map(&mut h, &base_doc, 5, 5);
    let other_doc = DocKey::Map(other_key.clone());
    send_layer(&mut h, &other_doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &other_doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(key.clone()),
            x: 5,
            y: 5,
        },
    );
    send_tool(&mut h, &other_doc, Tool::Brush);
    click_tile(&mut h, &other_doc, (1, 1));
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    assert!(
        !overlay.cells.iter().any(|(tile, kind)| *tile == (5, 0)
            && *kind == eostudio_render::map::WalkabilityKind::Unreachable),
        "inbound warp landing tile makes the right side reachable"
    );

    // View menu lists the toggle and turns the overlay off again.
    h.press_key(InputKey::Char('v'), Modifiers::ALT);
    let _ = h.render();
    let items = h.menu_items();
    let item = items
        .iter()
        .position(|(caption, _)| caption.replace('&', "") == "Walkability")
        .unwrap_or_else(|| panic!("View menu lists Walkability: {items:?}"));
    assert!(items[item].1);
    h.press_key(InputKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.send(Msg::View(crate::msg::ViewMsg::ToggleMapWalkability));
    let _ = h.render();
    // The destination map is active now; activate the source map and check it too.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    assert!(
        !map_doc_at(&h, &doc).show_walkability,
        "View > Walkability toggles the overlay off"
    );
    let legend = map_doc_at(&h, &doc).walkability_legend.expect("legend");
    assert!(!h.ui()[legend].is_visible());
}

#[test]
fn r2_mappaint_resize_from_anchor_moves_content_and_inbound_warps_one_undo_and_limits() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-resize-anchor") else {
        eprintln!("skipping r2 anchored resize test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 4, 4);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    // The relog position follows the anchored resize when it is set.
    set_relog(&mut h, &doc, 1, 1);
    // A new inn and a Teleport item both point at this map through every
    // coordinate-role group.
    let mut inn_cmd =
        edit::create_record_command(&h.app().open.as_ref().expect("open").project, "inns")
            .expect("inn create command");
    let inn_key = match &mut inn_cmd {
        Command::CreateRecord { key, record, .. } => {
            record.insert(
                "spawn_map".to_owned(),
                Value::Ref(RefValue::Key(key.clone())),
            );
            record.insert("spawn_x".to_owned(), Value::Int(2));
            record.insert("spawn_y".to_owned(), Value::Int(3));
            record.insert(
                "sleep_map".to_owned(),
                Value::Ref(RefValue::Key(key.clone())),
            );
            record.insert("sleep_x".to_owned(), Value::Int(1));
            record.insert("sleep_y".to_owned(), Value::Int(2));
            record.insert(
                "alternate_spawn_map".to_owned(),
                Value::Ref(RefValue::Key(key.clone())),
            );
            record.insert("alternate_spawn_x".to_owned(), Value::Int(0));
            record.insert("alternate_spawn_y".to_owned(), Value::Int(3));
            key.clone()
        }
        _ => panic!("create_record_command returns CreateRecord"),
    };
    // The inn points at the resize target map, not its own generated key.
    if let Command::CreateRecord { record, .. } = &mut inn_cmd {
        record.insert(
            "spawn_map".to_owned(),
            Value::Ref(RefValue::Key(key.clone())),
        );
        record.insert(
            "sleep_map".to_owned(),
            Value::Ref(RefValue::Key(key.clone())),
        );
        record.insert(
            "alternate_spawn_map".to_owned(),
            Value::Ref(RefValue::Key(key.clone())),
        );
    }
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: inn_cmd,
        coalesce: false,
    }));
    let _ = h.render();
    let _ = inn_key;

    // Ground tile at (1,1) and a warp on A pointing to B at (2,2).
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, (1, 1));
    let other_key = create_small_map(&mut h, &base_doc, 4, 4);
    let other_doc = DocKey::Map(other_key.clone());
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(other_key.clone()),
            x: 0,
            y: 0,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, (2, 2));
    // A warp on B leading to A at (1,1).
    h.send(Msg::Document(DocumentMsg::Activate(other_doc.clone())));
    let _ = h.render();
    send_layer(&mut h, &other_doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &other_doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(key.clone()),
            x: 1,
            y: 1,
        },
    );
    send_tool(&mut h, &other_doc, Tool::Brush);
    click_tile(&mut h, &other_doc, (0, 0));

    // Remembered tiles and selection on A.
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, (1, 1), (2, 2));
    center_tile(&mut h, &doc, (1, 1));
    let selection_before = map_doc_at(&h, &doc).edit.selection.expect("selection");
    let last_before = map_doc_at(&h, &doc).edit.last_painted_tile;
    assert_eq!(last_before, Some((2, 2)));
    let center_before = map_doc_at(&h, &doc).center;

    let (props_panel, width_spin, height_spin, anchor_canvas, resize_button) = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let size = props.size.as_ref().expect("size widgets");
        (
            props.panel,
            size.width,
            size.height,
            size.anchor,
            size.resize,
        )
    };
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    let _ = h.render();
    let hint = h.ui()[resize_button].hint_text().to_owned();
    assert!(
        hint.chars().count() <= 80 && !hint.contains('\n'),
        "resize tooltip stays one short line: {hint:?}"
    );
    let description = h
        .accessible(resize_button)
        .and_then(|accessible| accessible.description)
        .unwrap_or_default();
    assert!(
        description.contains("removed after confirmation") && !description.contains("reported"),
        "resize accessible description explains removals after confirmation: {description:?}"
    );
    // Click the bottom-right anchor cell.
    let rect = h.widget_rect(anchor_canvas).expect("anchor canvas visible");
    h.click(Point::new(rect.x + 1 + 2 * 12 + 5, rect.y + 1 + 2 * 12 + 5));
    let _ = h.render();
    assert_eq!(
        h.app().properties_dock.as_ref().expect("properties").anchor,
        edit::MapResizeAnchor::BottomRight
    );
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    // Growing 5 -> 7 tiles (stored 4 -> 6) with the right anchor shifts by +2.
    h.ui()[width_spin].set_value(7);
    h.ui()[height_spin].set_value(5);
    h.send(Msg::Map(MapMsg::ResizeRequest { doc: doc.clone() }));
    let _ = h.render();
    let _ = h.render();
    let map_a = project_map(&h, &key);
    assert_eq!(map_model::map_width(&map_a, &schema), 6);
    assert_eq!(map_model::map_height(&map_a, &schema), 4);
    assert_eq!(
        map_model::graphic_cell(&map_a, "ground", 3, 1),
        Some(7),
        "ground tile moved right by the anchor offset"
    );
    assert_eq!(
        map_model::map_relog_position(&map_a, &schema),
        Some((3, 1)),
        "the relog position moved with the content"
    );
    let warp_a = entity_layer_by_role(&schema, "warp").expect("warp");
    let records_a = map_model::entity_layer_records(&map_a, &warp_a.key);
    assert_eq!(
        entity_coord(&warp_a.fields, &records_a[0]),
        Some((4, 2)),
        "warp source coordinate moved with the map"
    );
    let map_b = project_map(&h, &other_key);
    let records_b = map_model::entity_layer_records(&map_b, &warp_a.key);
    let triple = map_model::entity_coord_triples(warp_a, &records_b[0])
        .into_iter()
        .next()
        .expect("warp destination triple");
    assert_eq!(
        (triple.x, triple.y),
        (3, 1),
        "inbound warp destination moved"
    );
    {
        let project = h.app().open.as_ref().expect("open").project.clone();
        let inn = project
            .tables
            .get("inns")
            .and_then(|table| table.get(&inn_key))
            .expect("inn record");
        assert_eq!(inn.get("spawn_x"), Some(&Value::Int(4)));
        assert_eq!(inn.get("spawn_y"), Some(&Value::Int(3)));
        assert_eq!(inn.get("sleep_x"), Some(&Value::Int(3)));
        assert_eq!(inn.get("sleep_y"), Some(&Value::Int(2)));
        assert_eq!(inn.get("alternate_spawn_x"), Some(&Value::Int(2)));
        assert_eq!(inn.get("alternate_spawn_y"), Some(&Value::Int(3)));
    }
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before + 1,
        "resize is one undo step over the map and other records"
    );
    // View and remembered tiles follow the shifted content.
    let map_doc = map_doc_at(&h, &doc);
    assert_eq!(map_doc.center, (center_before.0 + 2, center_before.1));
    assert_eq!(
        map_doc.edit.selection,
        Some(crate::map_edit::select::Selection {
            x0: selection_before.x0 + 2,
            y0: selection_before.y0,
            x1: selection_before.x1 + 2,
            y1: selection_before.y1,
        })
    );
    assert_eq!(map_doc.edit.last_painted_tile, Some((4, 2)));

    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let restored_a = project_map(&h, &key);
    assert_eq!(map_model::map_width(&restored_a, &schema), 4);
    assert_eq!(
        map_model::graphic_cell(&restored_a, "ground", 1, 1),
        Some(7),
        "one undo restores the map position"
    );
    assert_eq!(
        map_model::map_relog_position(&restored_a, &schema),
        Some((1, 1)),
        "one undo restores the relog position"
    );
    let restored_b = project_map(&h, &other_key);
    let restored_triple = map_model::entity_coord_triples(
        warp_a,
        &map_model::entity_layer_records(&restored_b, &warp_a.key)[0],
    )
    .into_iter()
    .next()
    .expect("restored warp triple");
    assert_eq!(
        (restored_triple.x, restored_triple.y),
        (1, 1),
        "the same undo restores inbound warp coordinates on the other map"
    );
    {
        let project = h.app().open.as_ref().expect("open").project.clone();
        let inn = project
            .tables
            .get("inns")
            .and_then(|table| table.get(&inn_key))
            .expect("inn record");
        assert_eq!(inn.get("spawn_x"), Some(&Value::Int(2)));
        assert_eq!(inn.get("sleep_x"), Some(&Value::Int(1)));
        assert_eq!(inn.get("alternate_spawn_x"), Some(&Value::Int(0)));
    }
    let map_doc = map_doc_at(&h, &doc);
    assert_eq!(map_doc.center, center_before);
    assert_eq!(map_doc.edit.selection, Some(selection_before));
    assert_eq!(map_doc.edit.last_painted_tile, last_before);
    {
        let undo = &h.app().documents[doc_index(&h, &doc)].undo;
        assert_eq!(
            undo.len(),
            undo_before + 1,
            "the undone resize remains as the single redo entry"
        );
        assert!(
            undo.redo_command().is_some(),
            "one undo restores the map and leaves the resize for redo"
        );
    }
    // Shrinking with the top-left anchor leaves the content in place, but
    // remembered tiles that now fall outside the map are cleared.
    let anchor_rect = h.widget_rect(anchor_canvas).expect("anchor grid visible");
    h.click(Point::new(anchor_rect.x + 1 + 5, anchor_rect.y + 1 + 5));
    let _ = h.render();
    assert_eq!(
        h.app().properties_dock.as_ref().expect("properties").anchor,
        edit::MapResizeAnchor::TopLeft
    );
    h.ui()[width_spin].set_value(1);
    h.ui()[height_spin].set_value(1);
    h.send(Msg::Map(MapMsg::ResizeRequest { doc: doc.clone() }));
    let _ = h.render();
    let _ = h.render();
    let dialog_form = h
        .app()
        .map_resize_dialog
        .expect("shrinking opens the resize confirmation");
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
    let map_doc = map_doc_at(&h, &doc);
    assert_eq!(
        map_doc.edit.selection, None,
        "a selection clipped by shrink is cleared"
    );
    assert_eq!(
        map_doc.edit.last_painted_tile, None,
        "last painted tile outside the shrunk map is cleared"
    );
    // The format limit is enforced even when set programmatically.
    h.ui()[width_spin].set_value(300);
    assert_eq!(h.ui()[width_spin].get_value(), 253);
    let open = h.app().open.as_ref().expect("open");
    assert!(
        edit::plan_map_resize(
            &open.project,
            &open.refs,
            &key,
            253,
            4,
            edit::MapResizeAnchor::TopLeft,
        )
        .is_err(),
        "a map cannot grow past the 0..=252 stored coordinate limit"
    );
}

#[test]
fn r2_mappaint_crop_clamps_links_and_names_relog_in_confirmation() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-crop-links") else {
        eprintln!("skipping r2 crop links test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let target_key = create_small_map(&mut h, &base_doc, 4, 4);
    let target_doc = DocKey::Map(target_key.clone());
    let source_key = create_small_map(&mut h, &target_doc, 4, 4);
    let source_doc = DocKey::Map(source_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    send_layer(&mut h, &source_doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &source_doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(target_key.clone()),
            x: 1,
            y: 1,
        },
    );
    send_tool(&mut h, &source_doc, Tool::Brush);
    click_tile(&mut h, &source_doc, (1, 1));
    click_tile(&mut h, &source_doc, (2, 1));
    {
        let source = project_map(&h, &source_key);
        assert_eq!(
            entity_layer_records(&source, &warp_layer.key).len(),
            2,
            "two inbound warp links exist"
        );
    }
    h.send(Msg::Document(DocumentMsg::Activate(target_doc.clone())));
    let _ = h.render();
    set_relog(&mut h, &target_doc, 1, 1);
    let (props_panel, width_spin, height_spin, anchor_canvas) = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let size = props.size.as_ref().expect("size widgets");
        (props.panel, size.width, size.height, size.anchor)
    };
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    let anchor_rect = h.widget_rect(anchor_canvas).expect("anchor visible");
    h.click(Point::new(
        anchor_rect.x + 1 + 2 * 12 + 5,
        anchor_rect.y + 1 + 2 * 12 + 5,
    ));
    let _ = h.render();
    assert_eq!(
        h.app().properties_dock.as_ref().expect("properties").anchor,
        edit::MapResizeAnchor::BottomRight
    );
    let open = h.app().open.as_ref().expect("open");
    let plan = edit::plan_map_resize(
        &open.project,
        &open.refs,
        &target_key,
        2,
        2,
        edit::MapResizeAnchor::BottomRight,
    )
    .expect("plan clamps instead of failing");
    assert_eq!(plan.summary.tiles_total(), 0);
    assert_eq!(plan.summary.grid_total(), 0);
    assert_eq!(plan.summary.entities_total(), 0);
    assert_eq!(plan.summary.links_moved_to_edge, 2);
    assert!(plan.summary.relog_removed);
    assert!(
        plan.has_removals(),
        "links and relog alone still require confirmation"
    );
    h.ui()[width_spin].set_value(3);
    h.ui()[height_spin].set_value(3);
    h.send(Msg::Map(MapMsg::ResizeRequest {
        doc: target_doc.clone(),
    }));
    let _ = h.render();
    let _ = h.render();
    let dialog_form = h
        .app()
        .map_resize_dialog
        .expect("confirmation opens even when only links and relog are affected");
    let labels: Vec<String> = h
        .widgets::<Label>()
        .into_iter()
        .map(|label| h.ui()[label].caption().to_owned())
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("2 links into this map move to its edge")),
        "confirmation names clamped links: {labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|label| label.contains("relog position") && label.contains("removed")),
        "confirmation names the removed relog position: {labels:?}"
    );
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
    {
        let open = h.app().open.as_ref().expect("open");
        let target = open.project.map_documents.get(&target_key).expect("target");
        assert_eq!(map_model::map_width(target, &schema), 2);
        assert_eq!(map_model::map_height(target, &schema), 2);
        assert_eq!(map_model::map_relog_position(target, &schema), None);
        let source = open.project.map_documents.get(&source_key).expect("source");
        let triples: Vec<_> = entity_layer_records(source, &warp_layer.key)
            .iter()
            .flat_map(|record| entity_coord_triples(&warp_layer, record))
            .collect();
        assert_eq!(triples.len(), 2);
        for triple in triples {
            assert_eq!(triple.map, RefValue::Key(target_key.clone()));
            assert_eq!(
                (triple.x, triple.y),
                (0, 0),
                "inbound link is stored at the nearest edge tile"
            );
        }
    }
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    {
        let open = h.app().open.as_ref().expect("open");
        let target = open.project.map_documents.get(&target_key).expect("target");
        assert_eq!(map_model::map_relog_position(target, &schema), Some((1, 1)));
        let source = open.project.map_documents.get(&source_key).expect("source");
        for record in entity_layer_records(source, &warp_layer.key) {
            let triple = entity_coord_triples(&warp_layer, record)
                .into_iter()
                .next()
                .expect("warp destination");
            assert_eq!((triple.x, triple.y), (1, 1));
        }
    }
    let _ = source_doc;
}

#[test]
fn r2_mappaint_tool_tile_and_stamps_carry_between_maps() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-carry") else {
        eprintln!("skipping r2 carry test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 5, 5);
    let doc_a = DocKey::Map(key_a);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc layer")
        .clone();
    let npc_key = project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.keys().next().cloned())
        .expect("an NPC");
    let npc_field = npc_layer
        .fields
        .iter()
        .find(|field| field.reference.is_some())
        .expect("npc ref field")
        .name
        .clone();
    let amount_field = npc_layer
        .fields
        .iter()
        .find(|field| field.role(&Role::Amount))
        .or_else(|| npc_layer.fields.iter().find(|field| field.name == "amount"))
        .map(|field| field.name.clone())
        .unwrap_or_else(|| "amount".to_owned());
    send_layer(&mut h, &doc_a, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc_a, MapEditMsg::ResetShape);
    send_edit(&mut h, &doc_a, MapEditMsg::ToggleShapeCell { dx: 1, dy: 1 });
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::ToggleGraphicMix {
            layer: "ground".to_owned(),
            graphic: 9,
        },
    );
    assert_eq!(map_doc_at(&h, &doc_a).edit.graphic_mix("ground"), &[7, 9]);
    send_tool(&mut h, &doc_a, Tool::Brush);
    click_tile(&mut h, &doc_a, (4, 4));
    let recent_a = map_doc_at(&h, &doc_a).edit.graphic_recent.clone();
    assert!(
        recent_a.get("ground").is_some_and(|row| !row.is_empty()),
        "painting records a recent tile"
    );
    send_tool(&mut h, &doc_a, Tool::Eraser);
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: npc_field.clone(),
            value: RefValue::Key(npc_key.clone()),
        },
    );
    let key_b = create_small_map(&mut h, &base_doc, 5, 5);
    let doc_b = DocKey::Map(key_b);
    let map_b = map_doc_at(&h, &doc_b);
    assert_eq!(
        map_b.edit.tool,
        Tool::Eraser,
        "tool carries to the next map"
    );
    assert_eq!(
        map_b.edit.graphic_selected("ground"),
        7,
        "selected palette tile carries"
    );
    assert_eq!(
        map_b.edit.shape,
        map_doc_at(&h, &doc_a).edit.shape,
        "brush shape carries with the tool"
    );
    assert_eq!(
        map_b.edit.graphic_mix("ground"),
        &[7, 9],
        "random mix carries to the next map"
    );
    let stamp = map_b.edit.stamp(&npc_layer.key).expect("stamp");
    assert_eq!(
        stamp
            .selected_record()
            .and_then(|record| record.get(&npc_field)),
        Some(&Value::Ref(RefValue::Key(npc_key))),
        "entity stamp carries to the next map"
    );

    // Changing the choices on B and switching back to the already open map A
    // carries the shared state into A as well.
    send_layer(&mut h, &doc_b, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 12,
        },
    );
    send_edit(&mut h, &doc_b, MapEditMsg::ResetShape);
    send_edit(&mut h, &doc_b, MapEditMsg::ToggleShapeCell { dx: 0, dy: 1 });
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::ToggleGraphicMix {
            layer: "ground".to_owned(),
            graphic: 13,
        },
    );
    send_tool(&mut h, &doc_b, Tool::Fill);
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::StampInt {
            layer: npc_layer.key.clone(),
            path: amount_field.clone(),
            value: 2,
        },
    );
    h.send(Msg::Document(DocumentMsg::Activate(doc_a.clone())));
    let _ = h.render();
    let map_a = map_doc_at(&h, &doc_a);
    assert_eq!(
        map_a.edit.tool,
        Tool::Fill,
        "switching to an already open map carries the tool"
    );
    assert_eq!(map_a.edit.graphic_selected("ground"), 12);
    assert_eq!(map_a.edit.graphic_mix("ground"), &[12, 13]);
    assert_eq!(
        map_a.edit.shape,
        map_doc_at(&h, &doc_b).edit.shape,
        "switching back carries the shape"
    );
    assert_eq!(
        map_a
            .edit
            .stamp(&npc_layer.key)
            .and_then(|stamp| stamp.selected_record())
            .and_then(|record| record.get(&amount_field)),
        Some(&Value::Int(2)),
        "switching back carries the stamp"
    );

    // Closing every document keeps the shared choices for the next map.
    for _ in 0..8 {
        h.send(Msg::Document(DocumentMsg::CloseAll));
        let _ = h.render();
        if h.app().documents.is_empty() {
            break;
        }
        h.send(Msg::Document(DocumentMsg::CloseBulkPromptResult(
            bevel::ModalResult::No,
        )));
        let _ = h.render();
    }
    assert!(h.app().documents.is_empty(), "all documents closed");
    h.send(Msg::Document(DocumentMsg::Open(base_doc.clone())));
    let _ = h.render();
    let reopened = map_doc_at(&h, &base_doc);
    assert_eq!(
        reopened.edit.tool,
        Tool::Fill,
        "choices survive after the last map was closed"
    );
    assert_eq!(reopened.edit.graphic_selected("ground"), 12);
    assert_eq!(reopened.edit.graphic_mix("ground"), &[12, 13]);
    assert_eq!(
        reopened
            .edit
            .stamp(&npc_layer.key)
            .and_then(|stamp| stamp.selected_record())
            .and_then(|record| record.get(&amount_field)),
        Some(&Value::Int(2))
    );
}

#[test]
fn r2_mappaint_tab_click_ctrl_tab_and_split_press_carry_edit_choices() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-carry-dock") else {
        eprintln!("skipping r2 tab carry test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key_a = create_small_map(&mut h, &base_doc, 5, 5);
    let doc_a = DocKey::Map(key_a);
    let key_b = create_small_map(&mut h, &doc_a, 5, 5);
    let doc_b = DocKey::Map(key_b.clone());
    let dock = h.app().dock;
    let dock_rect = h.widget_rect(dock).expect("dock host");
    let tab_a = h.ui()[dock].tab_rect(&doc_a.panel_id()).expect("map A tab");
    h.click(Point::new(
        dock_rect.x + tab_a.x + tab_a.width / 2,
        dock_rect.y + tab_a.y + tab_a.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc_a.panel_id().as_str()),
        "real tab click activates map A"
    );
    send_layer(&mut h, &doc_a, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 12,
        },
    );
    send_tool(&mut h, &doc_a, Tool::Eraser);

    let tab_b = h.ui()[dock].tab_rect(&doc_b.panel_id()).expect("map B tab");
    h.click(Point::new(
        dock_rect.x + tab_b.x + tab_b.width / 2,
        dock_rect.y + tab_b.y + tab_b.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc_b.panel_id().as_str()),
        "real tab click activates map B"
    );
    assert_eq!(
        map_doc_at(&h, &doc_b).edit.tool,
        Tool::Eraser,
        "a real tab click carries the tool"
    );
    assert_eq!(
        map_doc_at(&h, &doc_b).edit.graphic_selected("ground"),
        12,
        "a real tab click carries the palette tile"
    );

    // Prepare one ground tile and then different choices on B for Ctrl+Tab.
    send_layer(&mut h, &doc_b, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc_b, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc_b, Tool::Brush);
    click_tile(&mut h, &doc_b, (2, 2));
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key_b), "ground", 2, 2),
        Some(7),
        "B has a ground tile before the split press"
    );
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 14,
        },
    );
    send_tool(&mut h, &doc_b, Tool::Fill);

    h.ui().focus(dock);
    h.press_key(InputKey::Tab, Modifiers::CTRL);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc_a.panel_id().as_str()),
        "Ctrl+Tab activates the other map"
    );
    assert_eq!(
        map_doc_at(&h, &doc_a).edit.tool,
        Tool::Fill,
        "Ctrl+Tab carries the tool"
    );
    assert_eq!(
        map_doc_at(&h, &doc_a).edit.graphic_selected("ground"),
        14,
        "Ctrl+Tab carries the palette tile"
    );

    // Split A and B into separate groups, leaving B active in one half and A
    // active in the other. A now switches to Eraser; the first press in B's
    // half must use Eraser, not B's old Fill tool.
    h.send(Msg::Menu(MenuMsg::SplitEditor));
    let _ = h.render();
    assert!(h.ui()[dock].is_document_area_split());
    assert_ne!(
        h.ui()[dock].document_group_of(&doc_a.panel_id()),
        h.ui()[dock].document_group_of(&doc_b.panel_id()),
        "the two maps are in opposite split groups"
    );
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc_a.panel_id().as_str())
    );
    // Activate B in the left half, then A in the right half.
    let tab_b = h.ui()[dock]
        .tab_rect(&doc_b.panel_id())
        .expect("B tab in split half");
    h.click(Point::new(
        dock_rect.x + tab_b.x + tab_b.width / 2,
        dock_rect.y + tab_b.y + tab_b.height / 2,
    ));
    let _ = h.render();
    let b_viewport = map_doc_at(&h, &doc_b).viewport;
    let b_rect = h
        .widget_rect(b_viewport)
        .expect("B viewport visible in split");
    h.send(Msg::Map(MapMsg::Resize {
        doc: doc_b.clone(),
        size: bevel::Size::new(b_rect.width, b_rect.height),
    }));
    let _ = h.render();
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc_b.clone(),
        tile: Some((2, 2)),
    }));
    let _ = h.render();
    let tab_a = h.ui()[dock]
        .tab_rect(&doc_a.panel_id())
        .expect("A tab in split half");
    h.click(Point::new(
        dock_rect.x + tab_a.x + tab_a.width / 2,
        dock_rect.y + tab_a.y + tab_a.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc_a.panel_id().as_str())
    );
    send_tool(&mut h, &doc_a, Tool::Eraser);
    let (point, rect) = m47_v1_map_tile_point(&h, &doc_b, (2, 2)).expect("B tile 2,2 point");
    assert!(
        rect.contains(point),
        "B tile is visible in its split half: point {point:?} rect {rect:?}"
    );
    h.click(point);
    let _ = h.render();
    assert_eq!(
        h.ui()[dock].active_document_id(),
        Some(doc_b.panel_id().as_str()),
        "pressing in B's split half activates B"
    );
    assert_eq!(
        map_doc_at(&h, &doc_b).edit.tool,
        Tool::Eraser,
        "the first press in the other split half uses A's tool"
    );
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key_b), "ground", 2, 2),
        None,
        "the first press erases with the carried tool"
    );
}

#[test]
fn r2_mappaint_shared_edit_choices_reset_between_projects_and_on_close() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2 project reset test: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r2 project reset test: client data missing");
        return;
    };
    let temp = TempDir::new("r2-mappaint-project-reset");
    let config = temp.path.join("config");
    let project_a = temp.path.join("project_a");
    let project_b = temp.path.join("project_b");
    fs::create_dir_all(&config).expect("create config");
    import_test_project_with_client(&server, &client_dir, &project_a);
    import_test_project_with_client(&server, &client_dir, &project_b);
    let _hooks = TestHooks::set(Some(config), Some(project_a.clone()));
    let mut h = Harness::<App>::new(1100, 720).expect("a GPU adapter");
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project A load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let project = h.app().open.as_ref().expect("open A").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("map A");
    let doc = m47_v1_open_map(&mut h, &map_key);
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .clone();
    let npc_key = project
        .tables
        .get("npcs")
        .and_then(|npcs| npcs.keys().last().cloned())
        .expect("an NPC");
    let npc_field = npc_layer
        .fields
        .iter()
        .find(|field| field.reference.is_some())
        .expect("npc ref field")
        .name
        .clone();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 12,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Eraser);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: npc_field.clone(),
            value: RefValue::Key(npc_key.clone()),
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc)
            .edit
            .stamp(&npc_layer.key)
            .and_then(|stamp| stamp.selected_record())
            .and_then(|record| record.get(&npc_field)),
        Some(&Value::Ref(RefValue::Key(npc_key.clone()))),
        "project A has shared choices and a project-A NPC stamp"
    );

    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let deadline = Instant::now() + Duration::from_secs(60);
    while !h
        .app()
        .open
        .as_ref()
        .is_some_and(|open| open.path == project_b)
    {
        assert!(Instant::now() < deadline, "project B load timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let project_b_open = h.app().open.as_ref().expect("open B").project.clone();
    let map_b = find_town_map(&project_b_open)
        .or_else(|| find_map_with_ground(&project_b_open))
        .expect("map B");
    let doc_b = m47_v1_open_map(&mut h, &map_b);
    assert_eq!(
        map_doc_at(&h, &doc_b).edit.tool,
        Tool::Brush,
        "opening another project resets the carried tool"
    );
    assert_ne!(
        map_doc_at(&h, &doc_b).edit.graphic_selected("ground"),
        12,
        "opening another project resets carried palette tiles"
    );
    let carried_stamp_ref = map_doc_at(&h, &doc_b)
        .edit
        .stamp(&npc_layer.key)
        .and_then(|stamp| stamp.selected_record())
        .and_then(|record| record.get(&npc_field))
        .cloned();
    assert_ne!(
        carried_stamp_ref,
        Some(Value::Ref(RefValue::Key(npc_key.clone()))),
        "opening another project resets stamps from the old project"
    );

    // Make choices in B, close the project, and reopen it: they must reset.
    send_layer(&mut h, &doc_b, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 14,
        },
    );
    send_tool(&mut h, &doc_b, Tool::Fill);
    send_edit(
        &mut h,
        &doc_b,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: npc_field.clone(),
            value: RefValue::Key(npc_key.clone()),
        },
    );
    h.send(Msg::Menu(MenuMsg::CloseProject));
    let _ = h.render();
    assert!(h.app().open.is_none(), "project B closed");
    h.send(Msg::Menu(MenuMsg::OpenRecent(project_b.clone())));
    let deadline = Instant::now() + Duration::from_secs(60);
    while h.app().open.is_none() {
        assert!(Instant::now() < deadline, "project B reopen timed out");
        let _ = h.wait_for_message(Duration::from_millis(100));
    }
    let reopened = h.app().open.as_ref().expect("reopened B").project.clone();
    let map_reopened = find_town_map(&reopened)
        .or_else(|| find_map_with_ground(&reopened))
        .expect("reopened map");
    let doc_reopened = m47_v1_open_map(&mut h, &map_reopened);
    assert_eq!(
        map_doc_at(&h, &doc_reopened).edit.tool,
        Tool::Brush,
        "closing the project resets the carried tool"
    );
    assert_ne!(
        map_doc_at(&h, &doc_reopened)
            .edit
            .graphic_selected("ground"),
        14,
        "closing the project resets carried palette tiles"
    );
    assert_ne!(
        map_doc_at(&h, &doc_reopened)
            .edit
            .stamp(&npc_layer.key)
            .and_then(|stamp| stamp.selected_record())
            .and_then(|record| record.get(&npc_field))
            .cloned(),
        Some(Value::Ref(RefValue::Key(npc_key))),
        "closing the project resets stamps"
    );
}

#[test]
fn r2_mappaint_walkability_legend_fills_full_width_after_resize() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-legend") else {
        eprintln!("skipping r2 legend fill test: test data missing");
        return;
    };
    let doc = DocKey::Map(base_map);
    h.send(Msg::View(ViewMsg::ToggleMapWalkability));
    let _ = h.render();
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).show_walkability);
    let legend = map_doc_at(&h, &doc)
        .walkability_legend
        .expect("walkability legend");
    let face = [0xd4, 0xd0, 0xc8];
    let check_background = |h: &mut Harness<App>, label: &str| {
        let rect = h.widget_rect(legend).expect("legend visible");
        let image = h.render();
        let points = [
            (rect.x + 4, rect.y + rect.height - 3),
            (rect.x + rect.width - 4, rect.y + rect.height - 3),
            (rect.x + rect.width - 4, rect.y + 2),
        ];
        for (x, y) in points {
            let pixel = image.pixel(x as u32, y as u32);
            assert_eq!(
                [pixel[0], pixel[1], pixel[2]],
                face,
                "{label}: legend background at ({x},{y}) is toolbar gray across its full width {rect:?}"
            );
        }
        rect
    };
    let before = check_background(&mut h, "initial");
    let form = h.app().form;
    h.ui().set_form_size(form, 1000, 680);
    let _ = h.render();
    let _ = h.render();
    let after = check_background(&mut h, "after resize");
    assert!(
        after.width < before.width,
        "legend follows the resized map view: {} -> {}",
        before.width,
        after.width
    );
}

#[test]
fn r2_mappaint_drag_segment_defers_dock_refresh_until_stroke_end() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-drag-refresh") else {
        eprintln!("skipping r2 drag refresh test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    let _ = h.render();
    let entity_rev = h
        .app()
        .entity_list_dock
        .as_ref()
        .map(|dock| dock.revision)
        .expect("entity list dock");
    let props_rev = h
        .app()
        .properties_dock
        .as_ref()
        .map(|dock| dock.revision)
        .expect("properties dock");
    let (p1, _) = center_tile(&mut h, &doc, (2, 2));
    h.pointer_move(p1);
    h.pointer_down();
    let _ = h.render();
    let (p2, _) = m47_v1_map_tile_point(&h, &doc, (3, 2)).expect("next tile");
    h.pointer_move(p2);
    let _ = h.render();
    let project_rev = h.app().open.as_ref().expect("project").project.revision();
    assert!(project_rev > entity_rev, "the segment changed the project");
    assert_eq!(
        h.app().entity_list_dock.as_ref().expect("dock").revision,
        entity_rev,
        "Entity List is not rebuilt for a live drag segment"
    );
    assert_eq!(
        h.app().properties_dock.as_ref().expect("dock").revision,
        props_rev,
        "Map Properties is not rebuilt for a live drag segment"
    );
    h.pointer_up();
    let _ = h.render();
    assert_eq!(
        h.app().entity_list_dock.as_ref().expect("dock").revision,
        project_rev,
        "Entity List refreshes at stroke end"
    );
    assert_eq!(
        h.app().properties_dock.as_ref().expect("dock").revision,
        project_rev,
        "Map Properties refreshes at stroke end"
    );
}

#[test]
fn r2_mappaint_review_screenshots_at_1024_and_1920() {
    let Some(server) = eostudio_testdata::server() else {
        eprintln!("skipping r2 mappaint screenshots: server data missing");
        return;
    };
    let Some(client_dir) = eostudio_testdata::client() else {
        eprintln!("skipping r2 mappaint screenshots: client test data missing");
        return;
    };
    let temp = TempDir::new("r2-mappaint-shots");
    let config = temp.path.join("config");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&config).expect("create test config directory");
    let project = import_test_project_with_client(&server, &client_dir, &project_dir);
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a map");
    let schema = project.map_schema().expect("maps schema").clone();
    let spec_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
        .expect("spec layer");
    let spec_enum = schema.enum_def(&spec_layer.enum_name).expect("spec enum");
    let wall = i32::try_from(spec_enum.value("wall").expect("wall spec")).expect("wall value");
    let npc_boundary = i32::try_from(spec_enum.value("npc_boundary").expect("npc boundary"))
        .expect("npc boundary value");
    let _hooks = TestHooks::set(Some(config), Some(project_dir.clone()));

    for (width, height, label) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        set_startup_path_for_test(Some(project_dir.clone()));
        let mut h = Harness::<App>::new(width, height).expect("a GPU adapter");
        let form = h.app().form;
        h.ui().set_form_size(form, width as i32, height as i32);
        while h.app().open.is_none() {
            assert!(h.wait_for_message(Duration::from_secs(30)), "project load");
        }
        let doc = m47_v1_open_map(&mut h, &map_key);
        w2_settle_thumbs(&mut h);
        let _ = h.render();
        // Wait until the minimap's background tile decode has finished so the
        // second-review minimap screenshot shows the full sampled canvas.
        let minimap_source = h.app().bitmaps.as_ref().expect("bitmaps").clone();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let pending = h
                .app()
                .minimap_dock
                .as_ref()
                .is_some_and(|dock| dock.pending_colors);
            if !pending
                && h.app()
                    .minimap_dock
                    .as_ref()
                    .is_some_and(|dock| dock.draw_count > 0)
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "minimap did not finish its first draw at {label}"
            );
            minimap_source.wait_idle();
            h.run_timers_after(crate::map_edit::minimap::COLOR_RETRY_INTERVAL);
            let _ = h.render();
        }
        save_app_screenshot(&mut h, &format!("r2-mappaint2-minimap-{label}.png"));
        let center = map_doc_at(&h, &doc).center;
        center_tile(&mut h, &doc, center);
        // Paint a short wall and an NPC boundary beside the view centre so the
        // walkability overlay shows its colours in the review screenshot.
        send_layer(&mut h, &doc, LayerId::Grid(spec_layer.key.clone()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectGridValue {
                layer: spec_layer.key.clone(),
                value: wall,
            },
        );
        send_edit(&mut h, &doc, MapEditMsg::ResetShape);
        send_tool(&mut h, &doc, Tool::Brush);
        for dy in -3..=3 {
            click_tile(&mut h, &doc, (center.0 + 1, center.1 + dy));
        }
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectGridValue {
                layer: spec_layer.key.clone(),
                value: npc_boundary,
            },
        );
        for dy in -2..=2 {
            click_tile(&mut h, &doc, (center.0 + 2, center.1 + dy));
        }
        send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectGraphicTile {
                layer: "ground".to_owned(),
                graphic: 7,
            },
        );
        send_edit(&mut h, &doc, MapEditMsg::ResetShape);
        send_tool(&mut h, &doc, Tool::Brush);
        click_tile(&mut h, &doc, center);
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::ToggleGraphicMix {
                layer: "ground".to_owned(),
                graphic: 8,
            },
        );
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::ToggleGraphicMix {
                layer: "ground".to_owned(),
                graphic: 9,
            },
        );
        assert!(
            h.app()
                .palette_dock
                .as_ref()
                .expect("palette")
                .recent_values()
                .contains(&7),
            "screenshot setup records a recent tile"
        );
        if !map_doc_at(&h, &doc).show_walkability {
            h.send(Msg::View(ViewMsg::ToggleMapWalkability));
        }
        let _ = h.render();
        h.run_timers_after(Duration::from_millis(120));
        let _ = h.render();
        assert!(map_doc_at(&h, &doc).show_walkability);
        let legend = map_doc_at(&h, &doc)
            .walkability_legend
            .expect("walkability legend");
        assert!(h.ui()[legend].is_visible());

        save_app_screenshot(&mut h, &format!("r2-mappaint-overlay-npc-{label}.png"));
        save_app_screenshot(&mut h, &format!("r2-mappaint2-legend-{label}.png"));

        // Turn the overlay off for the painting preview screenshots so the
        // palette/line/fill previews read clearly.
        h.send(Msg::View(ViewMsg::ToggleMapWalkability));
        let _ = h.render();
        assert!(!map_doc_at(&h, &doc).show_walkability);

        // A tall wall or object palette cell exercises the aspect-preserving
        // full-bitmap hover preview.
        let project = h.app().open.as_ref().expect("open").project.clone();
        let source = h.app().bitmaps.as_ref().expect("bitmaps").clone();
        let map_schema = schema.map.as_ref().expect("map schema");
        let mut chosen = None;
        for layer in &map_schema.graphic_layers {
            if layer.fill_field.is_some() {
                continue;
            }
            let entries = palette::graphic_palette_graphics(&project, layer);
            for (index, graphic) in entries.iter().enumerate().take(24) {
                let Some(resource) = i64::from(*graphic)
                    .checked_add(i64::from(layer.resource_offset))
                    .and_then(|resource| u32::try_from(resource).ok())
                else {
                    continue;
                };
                let gfx = layer
                    .gfx
                    .strip_prefix("gfx")
                    .and_then(|digits| digits.parse::<u16>().ok());
                let Some(gfx) = gfx else {
                    continue;
                };
                let Some(image) = source.pixels(BitmapRef::new(gfx, resource)) else {
                    continue;
                };
                if image.height > image.width && image.height > 36 {
                    chosen = Some((layer.key.clone(), index, image.width, image.height));
                    break;
                }
            }
            if chosen.is_some() {
                break;
            }
        }
        let Some((tall_layer, tall_index, tall_width, tall_height)) = chosen else {
            panic!("test data has a tall object or wall palette tile");
        };
        send_layer(&mut h, &doc, LayerId::Graphic(tall_layer));
        let _ = h.render();
        let palette_panel = h.app().palette_dock.as_ref().expect("palette").panel;
        h.ui().activate_panel(palette_panel);
        let _ = h.render();
        let _ = h.render();
        let palette = h.app().palette_dock.as_ref().expect("palette");
        let canvas = palette.canvas.expect("palette canvas");
        let recent = palette.recent_canvas.expect("recent row");
        let palette_rect = h.widget_rect(canvas).expect("palette canvas visible");
        assert!(
            palette_rect.x >= 0 && palette_rect.y >= 0 && palette_rect.right() <= width as i32,
            "palette canvas is on screen at {label}: {palette_rect:?}"
        );
        let recent_rect = h.widget_rect(recent).expect("recent row visible");
        assert!(
            recent_rect.right() <= width as i32 + 8 && recent_rect.bottom() <= height as i32 + 8,
            "recent row is on screen at {label}: {recent_rect:?}"
        );
        let columns = (((palette_rect.width - 2) / 36).max(1)) as usize;
        let col = tall_index % columns;
        let row = tall_index / columns;
        let point = Point::new(
            palette_rect.x + 1 + col as i32 * 36 + 18,
            palette_rect.y + 1 + row as i32 * 36 + 18,
        );
        h.pointer_move(point);
        let _ = h.render();
        let _ = h.render();
        let hint = status_message_text(&mut h);
        assert!(
            hint.contains("on this map"),
            "hovered palette tile shows its usage count at {label}: {hint:?}"
        );
        assert_eq!(
            h.app()
                .palette_dock
                .as_ref()
                .expect("palette")
                .hover_preview_size(),
            Some((tall_width, tall_height)),
            "hover preview keeps the tall bitmap's proportions at {label}"
        );
        save_app_screenshot(&mut h, &format!("r2-mappaint-palette-hover-{label}.png"));

        let properties_panel = h.app().properties_dock.as_ref().expect("properties").panel;
        let anchor_canvas = h
            .app()
            .properties_dock
            .as_ref()
            .expect("properties")
            .size
            .as_ref()
            .expect("size widgets")
            .anchor;
        h.ui().activate_panel(properties_panel);
        let _ = h.render();
        let _ = h.render();
        let anchor_rect = h.widget_rect(anchor_canvas).expect("anchor grid visible");
        assert!(
            anchor_rect.x >= 0
                && anchor_rect.y >= 0
                && anchor_rect.right() <= width as i32 + 8
                && anchor_rect.bottom() <= height as i32 + 8,
            "resize anchor grid is on screen at {label}: {anchor_rect:?}"
        );
        save_app_screenshot(&mut h, &format!("r2-mappaint-resize-form-{label}.png"));

        // Shift line preview without moving the pointer after Shift is held.
        send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectGraphicTile {
                layer: "ground".to_owned(),
                graphic: 7,
            },
        );
        send_edit(&mut h, &doc, MapEditMsg::ResetShape);
        send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx: 1, dy: 0 });
        send_tool(&mut h, &doc, Tool::Brush);
        let line_start = center;
        click_tile(&mut h, &doc, line_start);
        let line_end = (line_start.0 + 4, line_start.1 + 1);
        let (line_point, viewport_rect) =
            m47_v1_map_tile_point(&h, &doc, line_end).expect("line endpoint point");
        assert!(
            viewport_rect.contains(line_point),
            "line endpoint is inside the map viewport at {label}: {line_point:?} in {viewport_rect:?}"
        );
        h.pointer_move(line_point);
        let _ = h.render();
        let viewport = map_doc_at(&h, &doc).viewport;
        h.focus_widget(viewport);
        let _ = h.render();
        assert!(
            h.has_focus(viewport),
            "map viewport holds keyboard focus at {label}"
        );
        h.key_down(InputKey::Shift, Modifiers::SHIFT);
        let _ = h.render();
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).edit.shift_held,
            "Shift held reaches the map viewport at {label}"
        );
        save_app_screenshot(&mut h, &format!("r2-mappaint-shift-line-{label}.png"));
        h.key_up(InputKey::Shift, Modifiers::NONE);
        let _ = h.render();

        // Fill preview covers the connected area under the pointer.
        send_edit(&mut h, &doc, MapEditMsg::ResetShape);
        send_tool(&mut h, &doc, Tool::Fill);
        let fill_tile = (line_start.0 + 1, line_start.1 - 1);
        let (fill_point, fill_rect) =
            m47_v1_map_tile_point(&h, &doc, fill_tile).expect("fill hover point");
        assert!(
            fill_rect.contains(fill_point),
            "fill hover tile is inside the map viewport at {label}: {fill_point:?} in {fill_rect:?}"
        );
        h.pointer_move(fill_point);
        let _ = h.render();
        let _ = h.render();
        assert!(
            map_doc_at(&h, &doc).fill_preview_cache.is_some(),
            "Fill hover builds the cached area preview at {label}"
        );
        save_app_screenshot(&mut h, &format!("r2-mappaint-fill-preview-{label}.png"));

        // Crop confirmation with inbound links clamped to the edge and a relog
        // position removed, captured at both review sizes.
        let target_key = create_small_map(&mut h, &doc, 4, 4);
        let target_doc = DocKey::Map(target_key.clone());
        let source_key = create_small_map(&mut h, &target_doc, 4, 4);
        let source_doc = DocKey::Map(source_key);
        let warp_layer = entity_layer_by_role(&schema, "warp")
            .expect("warp layer")
            .clone();
        send_layer(&mut h, &source_doc, LayerId::Entity(warp_layer.key.clone()));
        send_edit(
            &mut h,
            &source_doc,
            MapEditMsg::StampCoordSet {
                layer: warp_layer.key.clone(),
                map_path: "to.map".to_owned(),
                x_path: "to.x".to_owned(),
                y_path: "to.y".to_owned(),
                map: RefValue::Key(target_key.clone()),
                x: 1,
                y: 1,
            },
        );
        send_tool(&mut h, &source_doc, Tool::Brush);
        click_tile(&mut h, &source_doc, (1, 1));
        click_tile(&mut h, &source_doc, (2, 1));
        h.send(Msg::Document(DocumentMsg::Activate(target_doc.clone())));
        let _ = h.render();
        set_relog(&mut h, &target_doc, 1, 1);
        let (props_panel, width_spin, height_spin, anchor_canvas) = {
            let props = h.app().properties_dock.as_ref().expect("properties");
            let size = props.size.as_ref().expect("size widgets");
            (props.panel, size.width, size.height, size.anchor)
        };
        h.ui().activate_panel(props_panel);
        let _ = h.render();
        let anchor_rect = h.widget_rect(anchor_canvas).expect("anchor visible");
        h.click(Point::new(
            anchor_rect.x + 1 + 2 * 12 + 5,
            anchor_rect.y + 1 + 2 * 12 + 5,
        ));
        let _ = h.render();
        h.ui()[width_spin].set_value(3);
        h.ui()[height_spin].set_value(3);
        h.send(Msg::Map(MapMsg::ResizeRequest {
            doc: target_doc.clone(),
        }));
        let _ = h.render();
        let _ = h.render();
        assert!(
            h.app().map_resize_dialog.is_some(),
            "crop confirmation opens at {label}"
        );
        save_app_screenshot(&mut h, &format!("r2-mappaint2-crop-confirm-{label}.png"));
        h.press_key(InputKey::Escape, Modifiers::NONE);
        let _ = h.render();

        h.run_timers_after(Duration::from_millis(300));
        let _ = h.render();
        drop(h);
    }
}

#[test]
fn r2_mappaint_walkability_npc_boundary_is_npcs_blocked_and_player_open() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-walk-npc") else {
        eprintln!("skipping r2 walkability npc boundary test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 4, 4);
    let doc = DocKey::Map(key.clone());
    set_relog(&mut h, &doc, 1, 0);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let spec_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
        .expect("spec layer");
    let spec_enum = schema.enum_def(&spec_layer.enum_name).expect("spec enum");
    let wall = i32::try_from(spec_enum.value("wall").expect("wall spec")).expect("wall");
    let npc_boundary = i32::try_from(spec_enum.value("npc_boundary").expect("npc boundary"))
        .expect("npc boundary");
    send_layer(&mut h, &doc, LayerId::Grid(spec_layer.key.clone()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: wall,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    for y in 0..=4 {
        click_tile(&mut h, &doc, (3, y));
    }
    // Replace the wall tile with an NPC boundary: players may pass, NPCs may not.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: npc_boundary,
        },
    );
    click_tile(&mut h, &doc, (3, 2));
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    let find = |tile: (i32, i32)| {
        overlay
            .cells
            .iter()
            .find(|(at, _)| *at == tile)
            .map(|(_, kind)| *kind)
    };
    assert_eq!(
        find((3, 2)),
        Some(eostudio_render::map::WalkabilityKind::NpcsBlocked),
        "stored 17 is tinted as NPCs blocked"
    );
    assert_eq!(
        find((4, 0)),
        None,
        "players walk through NPC boundary tiles for reachability"
    );
}

#[test]
fn r2_mappaint_walkability_warp_clears_blocked_tiles() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-walk-warp") else {
        eprintln!("skipping r2 walkability warp test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 4, 4);
    let doc = DocKey::Map(key.clone());
    set_relog(&mut h, &doc, 1, 0);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let spec_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
        .expect("spec layer");
    let spec_enum = schema.enum_def(&spec_layer.enum_name).expect("spec enum");
    let wall = i32::try_from(spec_enum.value("wall").expect("wall spec")).expect("wall");
    send_layer(&mut h, &doc, LayerId::Grid(spec_layer.key.clone()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: wall,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    for y in 0..=4 {
        click_tile(&mut h, &doc, (3, y));
    }
    let before = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    assert!(
        before.cells.iter().any(|(tile, kind)| *tile == (4, 0)
            && *kind == eostudio_render::map::WalkabilityKind::Unreachable),
        "the wall blocks the right side before the warp exists"
    );
    let warp_layer = entity_layer_by_role(&schema, "warp").expect("warp").clone();
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(base_map),
            x: 0,
            y: 0,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    // A warp on a wall tile without a door is walkable.
    click_tile(&mut h, &doc, (3, 2));
    // A warp with a door can be opened: treat it as open too.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: warp_layer.key.clone(),
            path: "door".to_owned(),
            value: 1,
        },
    );
    click_tile(&mut h, &doc, (3, 3));
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    let find = |tile: (i32, i32)| {
        overlay
            .cells
            .iter()
            .find(|(at, _)| *at == tile)
            .map(|(_, kind)| *kind)
    };
    assert_eq!(find((3, 2)), None, "a warp clears a wall tile's blocking");
    assert_eq!(find((3, 3)), None, "a warp with a door is treated as open");
    assert_eq!(
        find((4, 0)),
        None,
        "the cleared warp tile reconnects the right side"
    );
    assert_eq!(
        find((3, 0)),
        Some(eostudio_render::map::WalkabilityKind::Blocked),
        "other wall tiles stay blocked"
    );
}

#[test]
fn r2_mappaint_walkability_relog_and_landing_start_rules() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-walk-start") else {
        eprintln!("skipping r2 walkability start rules test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 4, 4);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let spec_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
        .expect("spec layer");
    let spec_enum = schema.enum_def(&spec_layer.enum_name).expect("spec enum");
    let wall = i32::try_from(spec_enum.value("wall").expect("wall spec")).expect("wall");
    send_layer(&mut h, &doc, LayerId::Grid(spec_layer.key.clone()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: wall,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    for y in 0..=4 {
        click_tile(&mut h, &doc, (3, y));
    }
    let unreachable = |overlay: &eostudio_render::map::WalkabilityOverlay, tile: (i32, i32)| {
        overlay.cells.iter().any(|(at, kind)| {
            *at == tile && *kind == eostudio_render::map::WalkabilityKind::Unreachable
        })
    };
    // Default relog 0,0 is unset: only blocked tiles are shown.
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    assert!(
        !overlay
            .cells
            .iter()
            .any(|(_, kind)| *kind == eostudio_render::map::WalkabilityKind::Unreachable),
        "no valid start means only blocked tiles are tinted"
    );
    assert!(
        overlay.cells.iter().any(|(tile, kind)| *tile == (3, 0)
            && *kind == eostudio_render::map::WalkabilityKind::Blocked)
    );
    // Relog outside the map is ignored too.
    set_relog(&mut h, &doc, 10, 10);
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    assert!(!unreachable(&overlay, (4, 0)));
    assert!(
        !overlay
            .cells
            .iter()
            .any(|(_, kind)| *kind == eostudio_render::map::WalkabilityKind::Unreachable),
        "out-of-map relog is not a start"
    );
    // A relog on a blocked tile still starts the search there.
    set_relog(&mut h, &doc, 3, 2);
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    assert!(
        !overlay
            .cells
            .iter()
            .any(|(_, kind)| *kind == eostudio_render::map::WalkabilityKind::Unreachable),
        "a blocked relog start reaches the open tiles on both sides"
    );
    // An inbound warp landing on a wall also starts the search there.
    set_relog(&mut h, &doc, 0, 0);
    let warp_layer = entity_layer_by_role(&schema, "warp").expect("warp").clone();
    let other_key = create_small_map(&mut h, &base_doc, 4, 4);
    let other_doc = DocKey::Map(other_key);
    send_layer(&mut h, &other_doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &other_doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(key.clone()),
            x: 3,
            y: 2,
        },
    );
    send_tool(&mut h, &other_doc, Tool::Brush);
    click_tile(&mut h, &other_doc, (1, 1));
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &key,
        &schema,
    );
    assert!(!unreachable(&overlay, (4, 0)));
    // A landing outside the map is ignored: with no valid starts, show blocked only.
    let outside_key = create_small_map(&mut h, &base_doc, 4, 4);
    let outside_doc = DocKey::Map(outside_key.clone());
    send_layer(&mut h, &outside_doc, LayerId::Grid(spec_layer.key.clone()));
    send_edit(
        &mut h,
        &outside_doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: wall,
        },
    );
    send_tool(&mut h, &outside_doc, Tool::Brush);
    for y in 0..=4 {
        click_tile(&mut h, &outside_doc, (3, y));
    }
    let source_key = create_small_map(&mut h, &base_doc, 4, 4);
    let source_doc = DocKey::Map(source_key);
    send_layer(&mut h, &source_doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &source_doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(outside_key.clone()),
            x: 10,
            y: 10,
        },
    );
    send_tool(&mut h, &source_doc, Tool::Brush);
    click_tile(&mut h, &source_doc, (1, 1));
    let overlay = crate::map_edit::walkability::compute(
        &h.app().open.as_ref().expect("open").project,
        &outside_key,
        &schema,
    );
    assert!(
        !overlay
            .cells
            .iter()
            .any(|(_, kind)| *kind == eostudio_render::map::WalkabilityKind::Unreachable),
        "out-of-map landing is ignored and shows only blocked"
    );
}

#[test]
fn r2_mappaint_walkability_cache_recomputes_only_for_relevant_changes() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-walk-cache") else {
        eprintln!("skipping r2 walkability cache test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key.clone());
    set_relog(&mut h, &doc, 1, 1);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    h.send(Msg::View(ViewMsg::ToggleMapWalkability));
    let _ = h.render();
    let after_toggle = crate::map_edit::walkability::computed_count();
    click_tile(&mut h, &doc, (2, 2));
    let after_ground = crate::map_edit::walkability::computed_count();
    assert_eq!(
        after_ground, after_toggle,
        "painting ground tiles does not recompute the walkability overlay"
    );
    // Changing a spec tile recomputes the overlay.
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let spec_layer = schema
        .map
        .as_ref()
        .and_then(|map| map.grid_layers.first())
        .cloned()
        .expect("spec layer");
    let spec_enum = schema.enum_def(&spec_layer.enum_name).expect("spec enum");
    let wall = i32::try_from(spec_enum.value("wall").expect("wall spec")).expect("wall");
    send_layer(&mut h, &doc, LayerId::Grid(spec_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: spec_layer.key.clone(),
            value: wall,
        },
    );
    click_tile(&mut h, &doc, (4, 4));
    let after_spec = crate::map_edit::walkability::computed_count();
    assert!(
        after_spec > after_ground,
        "changing a spec tile recomputes the walkability overlay"
    );
    // Changing the relog position recomputes it as well.
    set_relog(&mut h, &doc, 2, 2);
    let after_relog = crate::map_edit::walkability::computed_count();
    assert!(
        after_relog > after_spec,
        "moving the relog position recomputes the walkability overlay"
    );
    // Adding a warp also recomputes it.
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".to_owned(),
            x_path: "to.x".to_owned(),
            y_path: "to.y".to_owned(),
            map: RefValue::Key(key.clone()),
            x: 0,
            y: 0,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, (5, 5));
    let after_warp = crate::map_edit::walkability::computed_count();
    assert!(
        after_warp > after_relog,
        "adding a warp recomputes the walkability overlay"
    );
}

#[test]
fn r2_mappaint_shift_key_updates_line_preview_without_mouse_move() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-shift-key") else {
        eprintln!("skipping r2 shift key test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 7, 7);
    let doc = DocKey::Map(key);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, (1, 1));
    let (hover_point, _) = m47_v1_map_tile_point(&h, &doc, (4, 1)).expect("hover point");
    h.pointer_move(hover_point);
    let _ = h.render();
    let viewport = map_doc_at(&h, &doc).viewport;
    h.focus_widget(viewport);
    let _ = h.render();
    let before_sprites = h.ui()[viewport].renderer().scene().sprites.len();
    assert_eq!(map_doc_at(&h, &doc).edit.last_painted_tile, Some((1, 1)));
    h.key_down(InputKey::Shift, Modifiers::SHIFT);
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).edit.shift_held,
        "pressing Shift updates the preview state without a mouse move"
    );
    let after_sprites = h.ui()[viewport].renderer().scene().sprites.len();
    assert!(
        after_sprites > before_sprites,
        "Shift press reveals line preview sprites immediately: {before_sprites} -> {after_sprites}"
    );
    h.key_up(InputKey::Shift, Modifiers::NONE);
    let _ = h.render();
    assert!(
        !map_doc_at(&h, &doc).edit.shift_held,
        "releasing Shift clears the line preview without a mouse move"
    );
    let restored_sprites = h.ui()[viewport].renderer().scene().sprites.len();
    assert!(restored_sprites < after_sprites);
}

#[test]
fn r2_mappaint_fill_hover_reuses_area_while_staying_inside_it() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-fill-cache") else {
        eprintln!("skipping r2 fill hover cache test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Fill);
    let (p1, _) = center_tile(&mut h, &doc, (2, 2));
    h.pointer_move(p1);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc)
            .fill_preview_cache
            .as_ref()
            .map(|cache| cache.computed),
        Some(1),
        "the first hover searches the fill area"
    );
    let (p2, _) = m47_v1_map_tile_point(&h, &doc, (3, 2)).expect("second hover tile");
    h.pointer_move(p2);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc)
            .fill_preview_cache
            .as_ref()
            .map(|cache| cache.computed),
        Some(1),
        "moving inside the same fill area reuses the cached area"
    );
    // A selection boundary changes the fill area and invalidates the cache.
    send_tool(&mut h, &doc, Tool::Select);
    w2_drag_select(&mut h, &doc, (1, 1), (3, 3));
    send_tool(&mut h, &doc, Tool::Fill);
    let (p3, _) = m47_v1_map_tile_point(&h, &doc, (2, 2)).expect("selection hover tile");
    h.pointer_move(p3);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc)
            .fill_preview_cache
            .as_ref()
            .map(|cache| cache.computed),
        Some(2),
        "a new selection boundary searches the area again"
    );
}

#[test]
fn r2_mappaint_hover_preview_uses_full_bitmap_proportions() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-hover-preview") else {
        eprintln!("skipping r2 hover preview test: test data missing");
        return;
    };
    let doc = DocKey::Map(base_map);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let source = h.app().bitmaps.as_ref().expect("bitmaps").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let mut chosen = None;
    for layer in &map_schema.graphic_layers {
        if layer.fill_field.is_some() {
            continue;
        }
        let entries = palette::graphic_palette_graphics(&project, layer);
        for (index, graphic) in entries.iter().enumerate().take(24) {
            let Some(resource) = i64::from(*graphic)
                .checked_add(i64::from(layer.resource_offset))
                .and_then(|resource| u32::try_from(resource).ok())
            else {
                continue;
            };
            let gfx = layer
                .gfx
                .strip_prefix("gfx")
                .and_then(|digits| digits.parse::<u16>().ok());
            let Some(gfx) = gfx else {
                continue;
            };
            let Some(image) = source.pixels(BitmapRef::new(gfx, resource)) else {
                continue;
            };
            if image.height > image.width && image.height > 36 {
                chosen = Some((layer.key.clone(), index, image.width, image.height));
                break;
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let Some((layer_key, index, width, height)) = chosen else {
        panic!("test data has a tall object or wall palette tile");
    };
    send_layer(&mut h, &doc, LayerId::Graphic(layer_key));
    let _ = h.render();
    let palette_ui = h.app().palette_dock.as_ref().expect("palette");
    let canvas = palette_ui.canvas.expect("palette canvas");
    let rect = h.widget_rect(canvas).expect("palette canvas visible");
    let columns = (((rect.width - 2) / 36).max(1)) as usize;
    let col = index % columns;
    let row = index / columns;
    let point = Point::new(
        rect.x + 1 + col as i32 * 36 + 18,
        rect.y + 1 + row as i32 * 36 + 18,
    );
    h.pointer_move(point);
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        h.app()
            .palette_dock
            .as_ref()
            .expect("palette")
            .hover_preview_size(),
        Some((width, height)),
        "hover preview draws the full bitmap with its own proportions"
    );
}

#[test]
fn r2_mappaint_update_refreshes_docks_once_after_deferred_stroke() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-refresh-once") else {
        eprintln!("skipping r2 dock refresh count test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    let (p1, _) = center_tile(&mut h, &doc, (2, 2));
    h.pointer_move(p1);
    let _ = h.render();
    let (p2, _) = m47_v1_map_tile_point(&h, &doc, (3, 2)).expect("second tile");
    let dock_before = h.app().dock_refresh_count;
    let live_before = h.app().live_reference_refresh_count;
    h.pointer_down();
    h.pointer_move(p2);
    h.pointer_up();
    assert_eq!(
        h.app().dock_refresh_count.saturating_sub(dock_before),
        1,
        "a finished stroke refreshes the map docks once, not twice"
    );
    assert_eq!(
        h.app()
            .live_reference_refresh_count
            .saturating_sub(live_before),
        1,
        "a finished stroke refreshes live references once, not twice"
    );
}

#[test]
fn r2_mappaint_painting_preview_map_promotes_tab() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-preview-paint") else {
        eprintln!("skipping r2 preview paint test: test data missing");
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let alt_key = project
        .map_documents
        .keys()
        .find(|key| **key != base_map)
        .cloned()
        .expect("a second map");
    let tree = h.app().project_tree;
    let maps_root = h.ui()[tree].find("table:maps").expect("Maps root");
    h.send(Msg::Tree(TreeMsg::Expand(maps_root)));
    let _ = h.render();
    let node = h.ui()[tree]
        .find(&format!("map:{}", alt_key.as_str()))
        .expect("map tree node");
    h.send(Msg::Tree(TreeMsg::Preview(node)));
    let _ = h.render();
    let _ = h.render();
    let doc = DocKey::Map(alt_key);
    let index = h
        .app()
        .documents
        .iter()
        .position(|document| document.key == doc)
        .expect("preview map document");
    assert!(h.app().documents[index].preview);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 7,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, (2, 2));
    let document = &h.app().documents[doc_index(&h, &doc)];
    assert!(
        !document.preview,
        "painting a preview map promotes it even when finalizing adds no new revision"
    );
    assert!(document.dirty);
    assert_eq!(document.undo.len(), 1);
}

#[test]
fn r2_mappaint_properties_content_rebuild_preserves_dock_state() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-props-states") else {
        eprintln!("skipping r2 properties state test: test data missing");
        return;
    };
    let map_doc = DocKey::Map(base_map.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let original_map = project_map(&h, &base_map);
    let width = map_model::map_width(&original_map, &schema);
    let (layer_key, old_records, index, outside_x) = schema
        .map
        .as_ref()
        .expect("map schema")
        .entity_layers
        .iter()
        .find_map(|layer| {
            let records = entity_layer_records(&original_map, &layer.key).to_vec();
            let index = records
                .iter()
                .position(|record| entity_coord(&layer.fields, record).is_some())?;
            Some((layer.key.clone(), records, index, (width + 5).min(252)))
        })
        .expect("an entity record to move outside the map");
    assert!(outside_x > width, "chosen coordinate is outside the map");
    let mut new_records = old_records.clone();
    let layer_def = schema
        .map
        .as_ref()
        .expect("map schema")
        .entity_layers
        .iter()
        .find(|layer| layer.key == layer_key)
        .expect("entity layer");
    map_model::set_entity_coord(layer_def, &mut new_records[index], outside_x, 0);
    let command = Command::SetMapEntityTiles {
        key: base_map.clone(),
        layer: layer_key,
        old: old_records,
        new: new_records,
    };
    let item_key = m47_v1_sorted_keys(&project, "items")
        .into_iter()
        .next()
        .expect("an item");

    let props = h.app().properties_dock.as_ref().expect("properties");
    let props_panel = props.panel;
    let project_panel = h.app().project_panel;
    let host = h.app().dock;
    let panel_id = crate::map_edit::properties::PROPERTIES_PANEL_ID;
    // Put Map Properties on the left side beside the Project tab so the test
    // also pins its remembered side and tab position.
    h.ui()
        .dock_to(props_panel, Some(project_panel), bevel::DockSide::Tabbed);
    let _ = h.render();
    let _ = h.render();

    let layout_entry = |h: &mut Harness<App>| {
        h.ui()
            .dock_layout(host)
            .expect("dock layout")
            .panels
            .into_iter()
            .find(|panel| panel.id == panel_id)
            .expect("Map Properties layout entry")
    };
    let placement = |entry: &bevel::DockPanelLayout| {
        (
            entry.side,
            entry.group,
            entry.order,
            entry.closed,
            entry.floating,
            entry.auto_hidden,
        )
    };
    let clipped_visible = |h: &mut Harness<App>| {
        let clipped = h
            .app()
            .properties_dock
            .as_ref()
            .expect("properties")
            .size
            .as_ref()
            .expect("size widgets")
            .clipped;
        h.ui()[clipped].is_visible()
    };
    let undo = |h: &mut Harness<App>| {
        let tree = h.app().project_tree;
        h.focus_widget(tree);
        let _ = h.render();
        h.send(Msg::Menu(MenuMsg::Undo));
        let _ = h.render();
    };
    let trigger_refresh = |h: &mut Harness<App>| {
        let anchor = h.app().properties_dock.as_ref().expect("properties").anchor;
        h.send(Msg::Map(MapMsg::ResizeAnchor {
            doc: map_doc.clone(),
            anchor,
        }));
        let _ = h.render();
        let _ = h.render();
    };
    let apply_outside = |h: &mut Harness<App>| {
        h.send(Msg::Command(CommandMsg::ApplyProjectForTest {
            command: command.clone(),
            coalesce: false,
        }));
        let _ = h.render();
        let _ = h.render();
    };

    let docked_entry = layout_entry(&mut h);
    assert_eq!(docked_entry.side, bevel::DockSide::Left);
    assert!(!docked_entry.closed);
    assert!(!docked_entry.auto_hidden);
    assert!(docked_entry.floating.is_none());

    // Open a record document: map docks become hidden while the map stays
    // open in the background.
    let _record_doc = m47_v1_open_record(&mut h, "items", &item_key);
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        h.ui()[host].is_panel_hidden(panel_id),
        Some(true),
        "record document hides the map docks"
    );

    // 1. Hidden while the map is edited in the background.
    let hidden_before = layout_entry(&mut h);
    assert_eq!(placement(&hidden_before), placement(&docked_entry));
    apply_outside(&mut h);
    trigger_refresh(&mut h);
    assert_eq!(
        placement(&layout_entry(&mut h)),
        placement(&hidden_before),
        "hidden rebuild keeps side, group and tab position"
    );
    assert_eq!(h.ui()[host].is_panel_hidden(panel_id), Some(true));
    assert!(
        clipped_visible(&mut h),
        "hidden content rebuilt with notice"
    );
    undo(&mut h);
    trigger_refresh(&mut h);
    assert_eq!(placement(&layout_entry(&mut h)), placement(&hidden_before));
    assert_eq!(h.ui()[host].is_panel_hidden(panel_id), Some(true));
    assert!(
        !clipped_visible(&mut h),
        "hidden content rebuilt without notice"
    );
    assert_eq!(project_map(&h, &base_map), original_map);

    // 2. Closed (programmatic: the panel is not closable from its caption).
    h.ui().unhide_panel(props_panel);
    let _ = h.render();
    h.ui().close_panel(props_panel);
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_closed(panel_id), Some(true));
    assert_eq!(h.ui()[host].is_panel_hidden(panel_id), Some(false));
    let closed_before = layout_entry(&mut h);
    assert!(closed_before.closed);
    assert_eq!(
        (
            closed_before.side,
            closed_before.group,
            closed_before.order,
            closed_before.floating,
            closed_before.auto_hidden,
        ),
        (
            docked_entry.side,
            docked_entry.group,
            docked_entry.order,
            docked_entry.floating,
            docked_entry.auto_hidden,
        )
    );
    apply_outside(&mut h);
    trigger_refresh(&mut h);
    assert_eq!(
        placement(&layout_entry(&mut h)),
        placement(&closed_before),
        "closed rebuild keeps side, group and tab position"
    );
    assert_eq!(h.ui()[host].is_panel_closed(panel_id), Some(true));
    assert_eq!(h.ui()[host].is_panel_hidden(panel_id), Some(false));
    assert!(clipped_visible(&mut h));
    undo(&mut h);
    trigger_refresh(&mut h);
    assert_eq!(placement(&layout_entry(&mut h)), placement(&closed_before));
    assert_eq!(h.ui()[host].is_panel_closed(panel_id), Some(true));
    assert!(!clipped_visible(&mut h));
    assert_eq!(project_map(&h, &base_map), original_map);

    // Return to the map and show Map Properties again for the remaining states.
    h.ui().show_panel(props_panel);
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(h.ui()[host].is_panel_closed(panel_id), Some(false));
    assert_eq!(h.ui()[host].is_panel_hidden(panel_id), Some(false));

    // 3. Auto-hidden (pinned away from its dock).
    assert!(h.ui().set_panel_auto_hidden(props_panel, true));
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::AutoHidden)
    );
    let auto_before = layout_entry(&mut h);
    assert!(auto_before.auto_hidden);
    assert_eq!(auto_before.side, bevel::DockSide::Left);
    apply_outside(&mut h);
    assert_eq!(
        placement(&layout_entry(&mut h)),
        placement(&auto_before),
        "auto-hidden rebuild keeps side, group, tab order and auto-hide state"
    );
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::AutoHidden)
    );
    assert!(clipped_visible(&mut h));
    undo(&mut h);
    assert_eq!(placement(&layout_entry(&mut h)), placement(&auto_before));
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::AutoHidden)
    );
    assert!(!clipped_visible(&mut h));
    assert_eq!(project_map(&h, &base_map), original_map);
    assert!(h.ui().set_panel_auto_hidden(props_panel, false));
    let _ = h.render();

    // 4. Floating in its own tool window.
    let float_rect = bevel::Rect::new(120, 110, 340, 420);
    h.ui().float(props_panel, float_rect);
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::Floating)
    );
    let floating_form = h.ui().floating_form(props_panel).expect("floating form");
    let float_before = layout_entry(&mut h);
    let float_rect_before = h.ui()[host].floating_rect(panel_id).expect("floating rect");
    assert_eq!(float_before.floating, Some(float_rect_before.into()));
    apply_outside(&mut h);
    assert_eq!(
        placement(&layout_entry(&mut h)),
        placement(&float_before),
        "floating rebuild keeps floating state and rectangle"
    );
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::Floating)
    );
    assert_eq!(h.ui().floating_form(props_panel), Some(floating_form));
    assert_eq!(
        h.ui()[host].floating_rect(panel_id),
        Some(float_rect_before)
    );
    assert!(clipped_visible(&mut h));
    undo(&mut h);
    assert_eq!(placement(&layout_entry(&mut h)), placement(&float_before));
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::Floating)
    );
    assert_eq!(h.ui().floating_form(props_panel), Some(floating_form));
    assert!(!clipped_visible(&mut h));
    assert_eq!(project_map(&h, &base_map), original_map);
    h.ui().redock(props_panel);
    let _ = h.render();
    assert_eq!(
        h.ui()[host].panel_state(panel_id),
        Some(bevel::DockPanelState::Docked)
    );
}

#[test]
fn r2_mappaint_map_properties_has_no_gap_or_horizontal_scroll() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mappaint-properties-layout")
    else {
        eprintln!("skipping r2 properties layout test: test data missing");
        return;
    };
    let doc = DocKey::Map(base_map.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let props_panel = h.app().properties_dock.as_ref().expect("properties").panel;
    h.ui().activate_panel(props_panel);
    let _ = h.render();
    let _ = h.render();
    let props = h.app().properties_dock.as_ref().expect("properties");
    let size = props.size.as_ref().expect("size widgets");
    let clipped = size.clipped;
    let anchor = size.anchor;
    let scroll = props.scroll;
    let body = props.body;
    let fill_field = schema
        .map
        .as_ref()
        .and_then(|map| map.graphic_layers.first())
        .and_then(|layer| layer.fill_field.clone());
    let fill_button = props.widgets.iter().find_map(|widget| match widget {
        crate::map_edit::properties::HeaderWidget::Graphic { field, button, .. }
            if Some(field) == fill_field.as_ref() =>
        {
            Some(*button)
        }
        _ => None,
    });
    let scroll_rect = h.widget_rect(scroll).expect("scroll box visible");
    let body_rect = h.widget_rect(body).expect("properties body visible");
    let anchor_rect = h.widget_rect(anchor).expect("anchor grid visible");
    assert!(
        !h.ui()[clipped].is_visible(),
        "the removed-content line is hidden when nothing is clipped"
    );
    if let Some(button) = fill_button {
        let button_rect = h.widget_rect(button).expect("fill graphic button visible");
        assert!(
            button_rect.y - (anchor_rect.y + anchor_rect.height) <= 10,
            "no empty gap under the anchor: anchor bottom {} next row top {}",
            anchor_rect.y + anchor_rect.height,
            button_rect.y
        );
    }
    assert!(
        body_rect.width <= scroll_rect.width - 20,
        "Map Properties fits its scroll box without a horizontal scrollbar: body {} scroll {}",
        body_rect.width,
        scroll_rect.width
    );

    // Moving an entity outside the map shows the removed-content notice via
    // refresh; the panel must rebuild so the notice reserves its own row
    // instead of covering the next field.
    let map = project_map(&h, &base_map);
    let width = map_model::map_width(&map, &schema);
    let (layer_key, old_records, index, outside_x) = schema
        .map
        .as_ref()
        .expect("map schema")
        .entity_layers
        .iter()
        .find_map(|layer| {
            let records = entity_layer_records(&map, &layer.key).to_vec();
            let index = records
                .iter()
                .position(|record| entity_coord(&layer.fields, record).is_some())?;
            Some((layer.key.clone(), records, index, (width + 5).min(252)))
        })
        .expect("an entity record to move outside the map");
    assert!(outside_x > width, "chosen coordinate is outside the map");
    let mut new_records = old_records.clone();
    let layer_def = schema
        .map
        .as_ref()
        .expect("map schema")
        .entity_layers
        .iter()
        .find(|layer| layer.key == layer_key)
        .expect("entity layer");
    map_model::set_entity_coord(layer_def, &mut new_records[index], outside_x, 0);
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: base_map.clone(),
            layer: layer_key,
            old: old_records,
            new: new_records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    let (rebuilt_panel, rebuilt_clipped, rebuilt_fill_button) = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let rebuilt_clipped = props.size.as_ref().expect("size widgets").clipped;
        let rebuilt_fill_button = props.widgets.iter().find_map(|widget| match widget {
            crate::map_edit::properties::HeaderWidget::Graphic { field, button, .. }
                if Some(field) == fill_field.as_ref() =>
            {
                Some(*button)
            }
            _ => None,
        });
        (props.panel, rebuilt_clipped, rebuilt_fill_button)
    };
    assert_eq!(
        rebuilt_panel, props_panel,
        "showing the removed-content notice keeps the Map Properties dock panel"
    );
    assert!(
        h.ui()[rebuilt_clipped].is_visible(),
        "clipped entity notice appears after refresh"
    );
    assert_eq!(
        h.ui()[rebuilt_clipped].caption().to_owned(),
        "1 entity is outside the map"
    );
    if let Some(button) = rebuilt_fill_button {
        let clipped_rect = h
            .widget_rect(rebuilt_clipped)
            .expect("clipped notice visible");
        let button_rect = h.widget_rect(button).expect("fill button visible");
        assert!(
            clipped_rect.bottom() <= button_rect.y,
            "the visible notice has its own reserved row: notice {clipped_rect:?}, next row {button_rect:?}"
        );
    }

    // Undoing back to no clipped entities rebuilds again and removes the row.
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    let (final_panel, final_clipped, final_anchor, final_fill_button) = {
        let props = h.app().properties_dock.as_ref().expect("properties");
        let size = props.size.as_ref().expect("size widgets");
        let final_fill_button = props.widgets.iter().find_map(|widget| match widget {
            crate::map_edit::properties::HeaderWidget::Graphic { field, button, .. }
                if Some(field) == fill_field.as_ref() =>
            {
                Some(*button)
            }
            _ => None,
        });
        (props.panel, size.clipped, size.anchor, final_fill_button)
    };
    assert_eq!(
        final_panel, props_panel,
        "hiding the removed-content notice keeps the Map Properties dock panel"
    );
    assert!(
        !h.ui()[final_clipped].is_visible(),
        "clipped entity notice hides after undo"
    );
    let anchor_rect = h
        .widget_rect(final_anchor)
        .expect("new anchor grid visible");
    if let Some(button) = final_fill_button {
        let button_rect = h.widget_rect(button).expect("new fill button visible");
        assert!(
            button_rect.y - (anchor_rect.y + anchor_rect.height) <= 10,
            "the hidden notice leaves no empty gap: anchor bottom {} next row top {}",
            anchor_rect.y + anchor_rect.height,
            button_rect.y
        );
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_fill_hover_on_largest_map() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("perf-fill-hover") else {
        eprintln!("skipping perf_map_fill_hover_on_largest_map: test data missing");
        return;
    };
    let _ = base_map;
    let form = h.app().form;
    h.ui().set_form_size(form, 1920, 1080);
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let largest = project
        .map_documents
        .iter()
        .max_by_key(|(_, map)| {
            let w = map_model::map_width(map, &schema) + 1;
            let h = map_model::map_height(map, &schema) + 1;
            (w.saturating_mul(h), w.max(h))
        })
        .map(|(key, _)| key.clone())
        .expect("a map");
    let doc = m47_v1_open_map(&mut h, &largest);
    let _ = h.render();
    let map = project_map(&h, &largest);
    let width = map_model::map_width(&map, &schema);
    let height = map_model::map_height(&map, &schema);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Fill);
    let start = ((width / 2).max(4), (height / 2).max(4));
    center_tile(&mut h, &doc, start);
    let points: Vec<Point> = (0..9)
        .map(|step| {
            let tile = (start.0 + step, start.1);
            let map_doc = map_doc_at(&h, &doc);
            let rect = h.widget_rect(map_doc.viewport).expect("viewport");
            let (sx, sy) = map_doc.tile_screen_point(tile);
            Point::new(rect.x + sx, rect.y + sy)
        })
        .collect();
    let mut ms = Vec::new();
    for point in &points {
        let started = Instant::now();
        h.pointer_move(*point);
        ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let avg = ms.iter().sum::<f64>() / ms.len().max(1) as f64;
    let mut sorted = ms.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted[sorted.len() / 2];
    let max = sorted.last().copied().unwrap_or(0.0);
    eprintln!(
        "perf map fill hover on largest map {largest} ({width}x{height}), area {}: avg {avg:.3} / median {median:.3} / max {max:.3} ms",
        map_doc_at(&h, &doc)
            .fill_preview_cache
            .as_ref()
            .map_or(0, |cache| cache.cells_len())
    );
    perf_budget("map fill hover move", median, 16.0, true);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_minimap_first_draw_on_largest_map() {
    let Some((_temp, _hooks, h, base_map)) = open_fixture("perf-minimap-first") else {
        eprintln!("skipping perf_map_minimap_first_draw_on_largest_map: test data missing");
        return;
    };
    let _ = base_map;
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let largest = project
        .map_documents
        .iter()
        .max_by_key(|(_, map)| {
            let w = map_model::map_width(map, &schema) + 1;
            let h = map_model::map_height(map, &schema) + 1;
            (w.saturating_mul(h), w.max(h))
        })
        .map(|(key, _)| key.clone())
        .expect("a map");
    let map = project.map_documents.get(&largest).expect("largest map");
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .path
        .to_string_lossy()
        .into_owned();
    let source = crate::bitmap_source::AppBitmapSource::new(std::sync::Arc::new(NativeFs), root);
    let (ms, pending) =
        crate::map_edit::minimap::timed_base_image_build(map, &schema, (276, 224), &source);
    source.wait_idle();
    eprintln!(
        "perf minimap first draw on largest map {largest}: {ms:.3} ms, pending_colors={pending}"
    );
    assert!(
        pending,
        "a cold first draw must not block on decoding ground bitmaps"
    );
    perf_budget("minimap first draw largest map", ms, 16.0, true);
}

#[test]
fn r5_map_palette_entity_forms_fit_the_narrow_panel() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-map-palette-fit", 1024, 768)
    else {
        eprintln!(
            "skipping r5_map_palette_entity_forms_fit_the_narrow_panel: test data is missing"
        );
        return;
    };
    let map_key = find_town_map(&project)
        .or_else(|| find_map_with_ground(&project))
        .expect("a town map");
    let doc = m47_v1_open_map(&mut h, &map_key);
    w2_settle_thumbs(&mut h);
    let schema = project.map_schema().expect("maps schema").clone();
    for (role, expected_help) in [
        (
            "sign",
            "Title and message appear in the sign window when a player clicks the sign.",
        ),
        (
            "npc_spawn",
            "Spawns copies of the chosen NPC here. Behavior controls movement; static NPCs use Direction.",
        ),
    ] {
        let layer = entity_layer_by_role(&schema, role)
            .unwrap_or_else(|| panic!("{role} layer"))
            .key
            .clone();
        send_layer(&mut h, &doc, LayerId::Entity(layer));
        let _ = h.render();
        let _ = h.render();
        let (panel, scroll, help_title, help_body) = {
            let palette = h.app().palette_dock.as_ref().expect("palette dock");
            (
                palette.panel,
                palette.scroll.expect("palette scroll box"),
                palette.help_title.expect("help title"),
                palette.help_body.expect("help body"),
            )
        };
        let panel_rect = h.widget_rect(panel).expect("palette panel visible");
        let scroll_rect = h.widget_rect(scroll).expect("palette scroll visible");
        let view = palette_scroll_view(&h, scroll);
        let title_rect = h.widget_rect(help_title).expect("help title visible");
        let body_rect = h.widget_rect(help_body).expect("help body visible");
        assert_eq!(h.ui()[help_body].caption(), expected_help);
        assert!(
            body_rect.x >= panel_rect.x + 2 && body_rect.right() <= panel_rect.right() - 2,
            "{role}: help text wraps inside the palette panel: body={body_rect:?} panel={panel_rect:?}"
        );
        assert!(
            title_rect.x >= panel_rect.x + 2 && title_rect.right() <= panel_rect.right() - 2,
            "{role}: help title stays inside the palette panel: title={title_rect:?} panel={panel_rect:?}"
        );
        let mut rects: Vec<(String, bevel::Rect)> = Vec::new();
        macro_rules! collect_widgets {
            ($ty:ty, $name:expr) => {
                for handle in h.widgets::<$ty>() {
                    if let Some(rect) = h.widget_rect(handle) {
                        if rect.y >= scroll_rect.y
                            && rect.y <= scroll_rect.bottom()
                            && rect.x >= scroll_rect.x
                            && rect.x < scroll_rect.right()
                        {
                            rects.push((format!("{} {:?}", $name, rect), rect));
                        }
                    }
                }
            };
        }
        collect_widgets!(bevel::Label, "label");
        collect_widgets!(bevel::Button<Msg>, "button");
        collect_widgets!(bevel::Edit<Msg>, "edit");
        collect_widgets!(bevel::Memo<Msg>, "memo");
        collect_widgets!(bevel::ComboBox<Msg>, "combo");
        collect_widgets!(bevel::SpinEdit<Msg>, "spin");
        collect_widgets!(bevel::LinkLabel<Msg>, "link");
        collect_widgets!(bevel::CheckBox<Msg>, "check");
        assert!(
            !rects.is_empty(),
            "{role}: palette form widgets are visible"
        );
        let mut widest = (String::new(), 0);
        for (name, rect) in &rects {
            assert!(
                rect.x >= view.x && rect.right() <= view.right(),
                "{role}: palette control fits the scroll box width with room for the scrollbar: {name}; scroll={scroll_rect:?} view={view:?}"
            );
            if rect.right() > widest.1 {
                widest = (name.clone(), rect.right());
            }
        }
        assert!(
            widest.1 <= view.right(),
            "{role}: widest palette control fits: {} right {} <= {}",
            widest.0,
            widest.1,
            view.right()
        );
        assert!(
            scroll_rect.width <= panel_rect.width,
            "{role}: scroll box stays inside the palette panel"
        );
    }
}

#[test]
fn r5_down_wall_keeps_tile_preview_and_minimap_picture() {
    let Some((mut h, _temp, _hooks, project)) =
        open_review_project("r5-down-wall-picture", 1024, 768)
    else {
        eprintln!(
            "skipping r5_down_wall_keeps_tile_preview_and_minimap_picture: test data is missing"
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
    send_layer(&mut h, &doc, LayerId::Graphic("down_wall".to_owned()));
    let _ = h.render();
    let _ = h.render();

    // The 1064 Down Wall tile thumbnails must not fill the image atlas and
    // drop the selected-tile preview drawn after the palette grid.
    let (palette, info_rect, minimap_rect) = {
        let palette = h.app().palette_dock.as_ref().expect("palette dock");
        let info = palette.selection_info.expect("selection info canvas");
        let minimap = h.app().minimap_dock.as_ref().expect("minimap dock").canvas;
        assert!(
            palette.selected_preview_size().is_some(),
            "Down Wall selected tile has a preview image"
        );
        (
            palette.panel,
            h.widget_rect(info).expect("selection info rect"),
            h.widget_rect(minimap).expect("minimap canvas rect"),
        )
    };
    assert!(h.widget_rect(palette).is_some());
    let image = h.render();
    let mut preview_colored = 0usize;
    for y in (info_rect.y + 4)..(info_rect.y + 52) {
        for x in (info_rect.x + 6)..(info_rect.x + 62) {
            let pixel = image.pixel(x as u32, y as u32);
            if pixel[0] != 212 || pixel[1] != 208 || pixel[2] != 200 {
                preview_colored += 1;
            }
        }
    }
    assert!(
        preview_colored > 40,
        "the selected Down Wall tile draws its picture in the selection strip: {preview_colored} non-background pixels"
    );
    let mut minimap_colored = 0usize;
    for y in minimap_rect.y.max(0)..minimap_rect.bottom().min(image.height as i32) {
        for x in minimap_rect.x.max(0)..minimap_rect.right().min(image.width as i32) {
            let pixel = image.pixel(x as u32, y as u32);
            let rgb = [pixel[0], pixel[1], pixel[2]];
            if rgb != [0x18, 0x1c, 0x20] && rgb != [0xff, 0xff, 0xff] && rgb != [0x20, 0xa0, 0xff] {
                minimap_colored += 1;
            }
        }
    }
    assert!(
        minimap_colored > 100,
        "the minimap still draws the map picture after switching to Down Wall: {minimap_colored} colored pixels"
    );
}

#[test]
fn r7_map_palette_and_picker_decide_backdrop_by_layer() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("r7-map-layer-backdrop") else {
        eprintln!(
            "skipping r7_map_palette_and_picker_decide_backdrop_by_layer: test data is missing"
        );
        return;
    };
    let doc = DocKey::Map(map_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("schema").clone();
    let ground = schema.graphic_layer("ground").expect("ground").clone();
    let top = schema.graphic_layer("top").expect("top").clone();
    assert_eq!(ground.gfx, "gfx003");
    assert_eq!(top.gfx, "gfx003");
    let root = h
        .app()
        .open
        .as_ref()
        .expect("open")
        .path
        .to_string_lossy()
        .into_owned();
    let resource = project
        .gfx_ids("gfx003")
        .into_iter()
        .filter(|id| *id >= 101)
        .find(|id| {
            project
                .gfx_load_image(&NativeFs, &root, "gfx003", *id)
                .ok()
                .is_some_and(|image| {
                    image
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0)
                })
        })
        .expect("a ground tile with black pixels");
    let graphic = i32::try_from(resource).expect("resource") - 100;

    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (ground_thumb, ground_preview) = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        (
            palette
                .thumbnail_image(graphic)
                .expect("ground palette thumbnail"),
            palette
                .preview_image_for(graphic)
                .expect("ground palette preview"),
        )
    };
    assert!(
        ground_thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "the Ground palette shows gfx003 opaque"
    );
    assert!(
        ground_preview
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[3] == 255),
        "the Ground hover/selected preview shows gfx003 opaque"
    );
    assert!(
        ground_thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == [8, 8, 8]),
        "the Ground palette uses the client near-black"
    );

    send_layer(&mut h, &doc, LayerId::Graphic("top".to_owned()));
    w2_settle_thumbs(&mut h);
    let _ = h.render();
    let (top_thumb, top_preview) = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        (
            palette
                .thumbnail_image(graphic)
                .expect("Top palette thumbnail"),
            palette
                .preview_image_for(graphic)
                .expect("Top palette preview"),
        )
    };
    assert!(
        top_thumb
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] == 0),
        "the Top palette shows the same gfx003 file see-through"
    );
    assert!(
        top_preview
            .rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] == 0),
        "the Top hover/selected preview shows the same gfx003 file see-through"
    );

    // The map header picker follows the layer definition it was opened for.
    let source = h.app().bitmaps.clone().expect("bitmap source");
    let form = h.app().form;
    for (layer, opaque) in [(&ground, true), (&top, false)] {
        let field = crate::map_edit::properties::GraphicHeaderField {
            file: layer.gfx.clone(),
            resource_offset: layer.resource_offset,
            layer_label: layer.label.clone(),
            layer_key: Some(layer.key.clone()),
        };
        let mut usage = MapUsageCache::default();
        let picker = crate::editor::gfx_picker::open_map_header_picker(
            h.ui(),
            form,
            &project,
            Some(&source),
            None,
            &mut usage,
            DocKey::Map(map_key.clone()),
            FieldPath::new("fill_tile"),
            &field,
        )
        .expect("layer picker");
        let image = picker
            .thumbnail_image(u32::try_from(graphic).expect("graphic"))
            .expect("picker thumbnail");
        if opaque {
            assert!(
                image
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| pixel[3] == 255),
                "the Ground layer picker shows gfx003 opaque"
            );
        } else {
            assert!(
                image
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] == 0),
                "the Top layer picker shows gfx003 see-through"
            );
        }
        let picker_form = picker.form;
        h.ui().close(picker_form);
    }
}

#[test]
fn r7_warps_rest_groups_cache_and_entity_list_has_no_color_swatches() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-rest") else {
        eprintln!("skipping r7 warps rest test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_warp = |x: i32, y: i32, dest: Option<&Key>, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        if let Some(dest) = dest {
            crate::map_edit::set_record_value_path(
                &mut record,
                &warp_layer.fields,
                "to.map",
                Value::Ref(RefValue::Key(dest.clone())),
            );
            crate::map_edit::set_record_value_path(
                &mut record,
                &warp_layer.fields,
                "to.x",
                Value::Int(i64::from(dx)),
            );
            crate::map_edit::set_record_value_path(
                &mut record,
                &warp_layer.fields,
                "to.y",
                Value::Int(i64::from(dy)),
            );
        }
        record
    };
    let records = vec![
        make_warp(0, 0, Some(&key), 5, 5),
        make_warp(1, 0, Some(&key), 6, 6),
        make_warp(2, 0, Some(&base_map), 2, 2),
        make_warp(4, 0, None, 0, 0),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open").project.clone();
    let map = project.map_documents.get(&key).expect("map");
    let groups = crate::map_edit::warps::map_warp_groups(&project, &schema, &key, map);
    assert_eq!(
        groups.groups().len(),
        2,
        "one local doorway and one other-map warp"
    );
    assert!(groups.group_of(0).is_some());

    // Groups are cached per map revision: idle frames and sub-tile pointer
    // moves never recompute them.
    let computes = map_doc_at(&h, &doc).warp_group_computes;
    assert!(computes >= 1);
    let _ = h.render();
    let _ = h.render();
    let rect = h
        .widget_rect(map_doc_at(&h, &doc).viewport)
        .expect("viewport");
    let (sx, sy) = map_doc_at(&h, &doc).tile_screen_point((2, 2));
    for delta in [0, 1, 2] {
        h.pointer_move(Point::new(rect.x + sx + delta, rect.y + sy));
        let _ = h.render();
    }
    assert_eq!(
        map_doc_at(&h, &doc).warp_group_computes,
        computes,
        "idle frames and sub-tile pointer moves do not recompute warp groups"
    );

    // Entity List rows no longer carry colour swatches.
    let rows = crate::map_edit::entity_list::collect_entities(&project, &key, map, &schema);
    let warp_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.layer_key == warp_layer.key)
        .collect();
    assert_eq!(warp_rows.len(), 4);
    let tree = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("Entity List dock")
        .tree;
    for row in &warp_rows {
        let node = h.ui()[tree].find(&row.key).expect("warp node");
        let image = h.ui()[tree].node_image(node).expect("row icon");
        let picture = h
            .app()
            .entity_list_dock
            .as_ref()
            .expect("dock")
            .images
            .get(image)
            .expect("image");
        assert!(
            picture.pixel(8, 8).a != 0,
            "warp rows still have a normal generic map icon"
        );
    }
    // The Warps layer eye hides both markers and landing outlines.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Entity(warp_layer.key.clone()),
            visible: false,
        },
    );
    let viewport = map_doc_at(&h, &doc).viewport;
    let scene = h.ui()[viewport].renderer().scene();
    assert!(
        scene.sprites.iter().all(|sprite| sprite.src.gfx
            != eostudio_render::map::EDITOR_MARKER_GFX
            || !(eostudio_render::map::WARP_LOCAL_MARKER
                ..=eostudio_render::map::WARP_LANDING_OUTLINE_MARKER)
                .contains(&sprite.src.id)),
        "hiding the Warps layer hides warp markers and landing outlines"
    );
}

#[test]
fn r7_warps_pointing_shows_group_status_fills_and_restores_rest() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-hover") else {
        eprintln!("skipping r7 warps hover test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 10, 10);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_warp = |x: i32, y: i32, dest: &Key, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(dest.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        record
    };
    let records = vec![
        make_warp(0, 0, &key, 5, 5),
        make_warp(1, 0, &key, 5, 5),
        make_warp(2, 0, &base_map, 2, 2),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    let (origin, rect) = center_tile(&mut h, &doc, (4, 4));
    let _ = origin;
    let point_for = |h: &Harness<App>, tile: (i32, i32)| {
        let map = map_doc_at(h, &doc);
        let (sx, sy) = map.tile_screen_point(tile);
        Point::new(rect.x + sx, rect.y + sy)
    };
    let fill_count = |h: &mut Harness<App>| {
        let viewport = map_doc_at(h, &doc).viewport;
        h.ui()[viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .filter(|sprite| {
                (eostudio_render::map::WARP_FILL_LOCAL_MARKER
                    ..=eostudio_render::map::WARP_FILL_OTHER_MARKER)
                    .contains(&sprite.src.id)
            })
            .count()
    };
    // Pointing at a warp names the destination and how many warps lead there.
    h.pointer_move(point_for(&h, (0, 0)));
    let _ = h.render();
    let status = map_doc_at(&h, &doc).status_full_context.clone();
    assert!(
        status.contains("Warp to ") && status.contains("(5, 5), 2 warps lead there"),
        "warp hover status is plain words: {status:?}"
    );
    assert!(fill_count(&mut h) > 0, "pointing at a warp fills its group");
    // Pointing at its local landing tile counts the warps landing here.
    h.pointer_move(point_for(&h, (5, 5)));
    let _ = h.render();
    let status = map_doc_at(&h, &doc).status_full_context.clone();
    assert_eq!(status, "2 warps land here");
    let viewport = map_doc_at(&h, &doc).viewport;
    assert!(
        h.ui()[viewport].renderer().scene().lines.is_empty(),
        "a pointed landing tile draws no lines"
    );
    // Leaving the warp restores the resting view and no fills remain.
    h.pointer_move(point_for(&h, (8, 8)));
    let _ = h.render();
    assert_eq!(
        fill_count(&mut h),
        0,
        "leaving restores the resting warp view"
    );
    let status = map_doc_at(&h, &doc).status_full_context.clone();
    assert!(
        !status.contains("warps lead there") && !status.contains("warps land here"),
        "no warp status off a warp or landing tile: {status:?}"
    );
}

#[test]
fn r7_warps_destination_picture_rests_caches_and_stays_inside_view() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-picture") else {
        eprintln!("skipping r7 warps picture test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 12, 12);
    let doc = DocKey::Map(key.clone());
    let dest_key = create_small_map(&mut h, &base_doc, 12, 12);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
    map_model::set_entity_coord(&warp_layer, &mut record, 3, 3);
    crate::map_edit::set_record_value_path(
        &mut record,
        &warp_layer.fields,
        "to.map",
        Value::Ref(RefValue::Key(dest_key.clone())),
    );
    crate::map_edit::set_record_value_path(&mut record, &warp_layer.fields, "to.x", Value::Int(5));
    crate::map_edit::set_record_value_path(&mut record, &warp_layer.fields, "to.y", Value::Int(5));
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: vec![record],
        },
        coalesce: false,
    }));
    let _ = h.render();
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    let (_, rect) = center_tile(&mut h, &doc, (3, 3));
    let point = {
        let map = map_doc_at(&h, &doc);
        let (sx, sy) = map.tile_screen_point((3, 3));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.pointer_move(point);
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).warp_picture_caption().is_none(),
        "the picture waits for a rest before appearing"
    );
    // Panning or dragging keeps it away.
    h.mouse_button(MouseButton::Right, true);
    h.pointer_move(Point::new(point.x + 10, point.y));
    h.run_timers_after(Duration::from_millis(300));
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).warp_picture_caption().is_none(),
        "no destination picture while dragging"
    );
    h.mouse_button(MouseButton::Right, false);
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(300));
    let _ = h.render();
    let caption = map_doc_at(&h, &doc)
        .warp_picture_caption()
        .expect("picture appears after the rest");
    let dest_name =
        crate::display::map_name(&h.app().open.as_ref().expect("open").project, &dest_key);
    assert_eq!(
        caption,
        format!("{dest_name} (5, 5)"),
        "caption names the destination map and landing tile"
    );
    // The frame stays inside the view and never covers the pointed tile.
    let (vw, vh) = map_doc_at(&h, &doc).viewport_size;
    let frame = map_doc_at(&h, &doc)
        .warp_picture_rect()
        .expect("picture frame rect");
    assert!(
        frame.x >= 0 && frame.y >= 0 && frame.right() <= vw && frame.bottom() <= vh,
        "picture stays inside the view: {frame:?} in {vw}x{vh}"
    );
    let (tx, ty) = map_doc_at(&h, &doc).tile_screen_point((3, 3));
    assert!(
        !(tx >= frame.x && tx < frame.right() && ty >= frame.y && ty < frame.bottom()),
        "picture never covers the pointed tile: tile {tx},{ty} frame {frame:?}"
    );
    // Compare the actual on-screen rectangles: the overlay canvas must sit on
    // the map viewport (including the Layers panel offset), and the drawn
    // frame must keep the pointed tile and its 8 px margin clear.
    let viewport_handle = map_doc_at(&h, &doc).viewport;
    let viewport_rect = h.widget_rect(viewport_handle).expect("viewport rect");
    let canvas = map_doc_at(&h, &doc)
        .warp_picture_canvas()
        .expect("picture canvas handle");
    let canvas_rect = h.widget_rect(canvas).expect("picture canvas rect");
    assert_eq!(
        canvas_rect, viewport_rect,
        "the picture canvas is laid over the map viewport, not the content corner"
    );
    let frame_screen = bevel::Rect::new(
        canvas_rect.x + frame.x,
        canvas_rect.y + frame.y,
        frame.width,
        frame.height,
    );
    let zoom = f64::from(map_doc_at(&h, &doc).zoom.max(1)) / 100.0;
    let half_w = (32.0 * zoom).ceil() as i32;
    let half_h = (16.0 * zoom).ceil() as i32;
    let tile_screen = bevel::Rect::new(
        viewport_rect.x + tx - half_w,
        viewport_rect.y + ty - half_h,
        half_w * 2,
        half_h * 2,
    );
    let tile_margin = bevel::Rect::new(
        tile_screen.x - 8,
        tile_screen.y - 8,
        tile_screen.width + 16,
        tile_screen.height + 16,
    );
    let touches = frame_screen.x < tile_margin.right()
        && tile_margin.x < frame_screen.right()
        && frame_screen.y < tile_margin.bottom()
        && tile_margin.y < frame_screen.bottom();
    assert!(
        !touches,
        "picture frame {frame_screen:?} keeps the pointed tile {tile_screen:?} and 8 px clear"
    );
    // The picture is rendered in the background; wait for it, then a second
    // visit reuses the cached image immediately.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !map_doc_at(&h, &doc).warp_picture_image_ready() {
        assert!(
            Instant::now() < deadline,
            "destination picture render timed out"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    // The picture takes no mouse input: pointing at it reaches the map
    // underneath instead of being swallowed.
    {
        let frame = map_doc_at(&h, &doc)
            .warp_picture_rect()
            .expect("picture frame rect");
        let local = (frame.x + frame.width / 2, frame.y + frame.height / 2);
        let viewport = map_doc_at(&h, &doc).viewport;
        let rect = h.widget_rect(viewport).expect("viewport");
        h.pointer_move(Point::new(rect.x + local.0, rect.y + local.1));
        let _ = h.render();
        assert_eq!(
            map_doc_at(&h, &doc).hovered_tile(),
            Some(map_doc_at(&h, &doc).tile_at_point(local)),
            "the map under the picture still receives pointer hovers"
        );
    }
    h.pointer_move(Point::new(rect.x + 10, rect.y + 10));
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).warp_picture_caption().is_none(),
        "leaving the warp hides the picture"
    );
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(300));
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).warp_picture_image_ready(),
        "the cached destination picture shows immediately after the rest"
    );
}

#[test]
fn r7_warps_destination_picture_never_covers_the_pointed_tile_anywhere_in_view() {
    // Every tile that intersects the view at the two review view sizes, at
    // three zooms, with and without the Layers panel column taking its width.
    let rect_distance = |a: bevel::Rect, b: bevel::Rect| -> i32 {
        let dx = if a.right() <= b.x {
            b.x - a.right()
        } else if b.right() <= a.x {
            a.x - b.right()
        } else {
            0
        };
        let dy = if a.bottom() <= b.y {
            b.y - a.bottom()
        } else if b.bottom() <= a.y {
            a.y - b.bottom()
        } else {
            0
        };
        dx * dx + dy * dy
    };
    let mut checked = 0usize;
    for (window_w, window_h) in [(1200i32, 900i32), (640, 400)] {
        for with_layers in [false, true] {
            let view_w = window_w
                - if with_layers {
                    crate::map_edit::layers::LAYERS_WIDTH
                } else {
                    0
                };
            let view = (view_w, window_h);
            for zoom in [50u16, 100, 200] {
                let camera = crate::map_doc::camera_for_center(view, (50, 50), zoom);
                let scale = f64::from(zoom) / 100.0;
                let half_w = (32.0 * scale).ceil() as i32;
                let half_h = (16.0 * scale).ceil() as i32;
                for x in 0..100 {
                    for y in 0..100 {
                        let (ox, oy) = eostudio_render::map::tile_to_view((0, 0), (x, y));
                        let sx = ((f64::from(ox + 32) - camera.0) * scale).round() as i32;
                        let sy = ((f64::from(oy + 16) - camera.1) * scale).round() as i32;
                        let pointed =
                            bevel::Rect::new(sx - half_w, sy - half_h, half_w * 2, half_h * 2);
                        if pointed.right() <= 0
                            || pointed.x >= view_w
                            || pointed.bottom() <= 0
                            || pointed.y >= window_h
                        {
                            continue;
                        }
                        let frame = crate::map_doc::place_warp_picture_rect(view, pointed, &[])
                            .expect("a frame fits for every tile in the view");
                        assert!(
                            frame.x >= 0
                                && frame.y >= 0
                                && frame.right() <= view_w
                                && frame.bottom() <= window_h,
                            "{view:?} at {zoom}% layers={with_layers}: frame {frame:?} for tile {x},{y} leaves the view"
                        );
                        let padded = bevel::Rect::new(
                            pointed.x - 8,
                            pointed.y - 8,
                            pointed.width + 16,
                            pointed.height + 16,
                        );
                        let touches = frame.x < padded.right()
                            && padded.x < frame.right()
                            && frame.y < padded.bottom()
                            && padded.y < frame.bottom();
                        assert!(
                            !touches,
                            "{view:?} at {zoom}% layers={with_layers}: frame {frame:?} covers pointed tile {pointed:?} at {x},{y}"
                        );
                        assert!(
                            rect_distance(frame, pointed) <= 16 * 16,
                            "{view:?} at {zoom}% layers={with_layers}: frame {frame:?} leaves a large gap to tile {pointed:?} at {x},{y}"
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 10_000, "checked many tile positions: {checked}");
}

#[test]
fn r7_warps_select_picks_group_and_brush_destination_shows_and_updates_it() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-pick") else {
        eprintln!("skipping r7 warps pick test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 12, 12);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_warp = |x: i32, y: i32, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(key.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        record
    };
    let records = vec![
        make_warp(0, 0, 8, 8),
        make_warp(1, 0, 8, 8),
        make_warp(2, 2, 6, 6),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc, Tool::Select);
    let fill_at = |h: &mut Harness<App>, tile: (i32, i32)| -> Option<u8> {
        let viewport = map_doc_at(h, &doc).viewport;
        let origin = eostudio_render::map::tile_to_view((0, 0), tile);
        h.ui()[viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .find(|sprite| {
                sprite.dst == origin
                    && (eostudio_render::map::WARP_FILL_LOCAL_MARKER
                        ..=eostudio_render::map::WARP_FILL_OTHER_MARKER)
                        .contains(&sprite.src.id)
            })
            .and_then(|sprite| match sprite.blend {
                eostudio_render::Blend::Alpha(alpha) => Some(alpha),
                _ => None,
            })
    };
    let (_, rect) = center_tile(&mut h, &doc, (4, 4));
    let point_for = |h: &Harness<App>, tile: (i32, i32)| {
        let map = map_doc_at(h, &doc);
        let (sx, sy) = map.tile_screen_point(tile);
        Point::new(rect.x + sx, rect.y + sy)
    };
    // Select-clicking a warp keeps its group shown after the pointer moves away.
    let warp_point = point_for(&h, (0, 0));
    h.click(warp_point);
    let _ = h.render();
    h.pointer_move(point_for(&h, (4, 4)));
    let _ = h.render();
    assert!(
        fill_at(&mut h, (0, 0)).is_some()
            && fill_at(&mut h, (1, 0)).is_some()
            && fill_at(&mut h, (2, 2)).is_none(),
        "clicking a warp with Select keeps its group shown and other groups quiet"
    );
    // Esc releases the picked group.
    let viewport = map_doc_at(&h, &doc).viewport;
    h.focus_widget(viewport);
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert!(
        fill_at(&mut h, (0, 0)).is_none(),
        "Esc releases the picked warp group"
    );
    // Clicking a local landing tile picks its group; clicking empty ground releases it.
    center_tile(&mut h, &doc, (8, 8));
    let landing_point = point_for(&h, (8, 8));
    h.click(landing_point);
    let _ = h.render();
    h.pointer_move(point_for(&h, (4, 4)));
    let _ = h.render();
    assert!(
        fill_at(&mut h, (0, 0)).is_some(),
        "clicking a landing tile keeps its group shown"
    );
    let empty_point = point_for(&h, (4, 4));
    h.click(empty_point);
    let _ = h.render();
    assert!(
        fill_at(&mut h, (0, 0)).is_none(),
        "clicking empty ground releases the picked group"
    );

    // With a warp destination in the brush and Brush active, its group stays
    // shown at the weaker fill and painting/erasing updates it live.
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".into(),
            x_path: "to.x".into(),
            y_path: "to.y".into(),
            map: RefValue::Key(key.clone()),
            x: 6,
            y: 6,
        },
    );
    h.pointer_move(point_for(&h, (4, 4)));
    let _ = h.render();
    let weak = fill_at(&mut h, (2, 2)).expect("brush destination shows its group");
    assert_eq!(weak, eostudio_render::map::WARP_HIGHLIGHT_FILL_ALPHA);
    assert!(
        fill_at(&mut h, (0, 0)).is_none(),
        "other warp groups are not filled while the brush has a destination"
    );
    // Paint a neighbouring warp with the same destination: it joins the group.
    let new_point = point_for(&h, (3, 2));
    h.click(new_point);
    let _ = h.render();
    h.pointer_move(point_for(&h, (4, 4)));
    let _ = h.render();
    assert!(
        fill_at(&mut h, (3, 2)).is_some(),
        "painting a warp adds its tile to the shown group live"
    );
    // Eraser removes it from the group.
    send_tool(&mut h, &doc, Tool::Eraser);
    h.click(new_point);
    let _ = h.render();
    h.pointer_move(point_for(&h, (4, 4)));
    let _ = h.render();
    assert!(
        fill_at(&mut h, (3, 2)).is_none(),
        "erasing a warp takes its tile out of the shown group live"
    );
}

#[test]
fn r7_warps_drag_local_landing_moves_group_and_asks_for_other_maps() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-landing-drag") else {
        eprintln!("skipping r7 warps landing drag test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 12, 12);
    let doc = DocKey::Map(key.clone());
    let other_key = create_small_map(&mut h, &base_doc, 12, 12);
    let other_doc = DocKey::Map(other_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_warp = |x: i32, y: i32, dest: &Key, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(dest.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        record
    };
    // A doorway on the main map: two source tiles, two neighbouring landings.
    let local_records = vec![make_warp(0, 0, &key, 5, 5), make_warp(1, 0, &key, 6, 5)];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: local_records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    // A warp on another map landing on the first landing tile, plus one elsewhere.
    let other_records = vec![make_warp(2, 2, &key, 5, 5), make_warp(3, 3, &key, 9, 9)];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: other_doc.clone(),
        command: Command::SetMapEntityTiles {
            key: other_key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: other_records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    r2_mb_activate(&mut h, &doc);
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc, Tool::Select);
    let (_, rect) = center_tile(&mut h, &doc, (5, 5));
    let point_for = |h: &Harness<App>, tile: (i32, i32)| {
        let map = map_doc_at(h, &doc);
        let (sx, sy) = map.tile_screen_point(tile);
        Point::new(rect.x + sx, rect.y + sy)
    };
    let dest_of = |h: &Harness<App>, map_key: &Key, source: (i32, i32)| -> (i32, i32) {
        let project = &h.app().open.as_ref().expect("open").project;
        let schema = project.map_schema().expect("schema");
        let layer = entity_layer_by_role(schema, "warp").expect("warp layer");
        let map = project.map_documents.get(map_key).expect("map");
        let record = entity_layer_records(map, &layer.key)
            .iter()
            .find(|record| entity_coord(&layer.fields, record) == Some(source))
            .expect("warp at source");
        let x = crate::map_edit::record_value_path(record, "to.x")
            .and_then(map_model::value_i32)
            .unwrap_or(0);
        let y = crate::map_edit::record_value_path(record, "to.y")
            .and_then(map_model::value_i32)
            .unwrap_or(0);
        (x, y)
    };
    let before_main = project_map(&h, &key);
    let before_other = project_map(&h, &other_key);
    let viewport = map_doc_at(&h, &doc).viewport;
    h.focus_widget(viewport);
    let from = point_for(&h, (5, 5));
    let to = point_for(&h, (7, 6));
    // Press and drag: preview appears while the map data is unchanged.
    h.pointer_move(from);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(to);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).warp_landing_preview,
        Some(vec![(7, 6), (8, 6)]),
        "dragging previews all doorway landings moved by the same distance"
    );
    assert_eq!(
        dest_of(&h, &key, (0, 0)),
        (5, 5),
        "the map is not changed before the drag ends"
    );
    // Esc cancels the drag.
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).warp_landing_drag.is_none());
    assert_eq!(dest_of(&h, &key, (0, 0)), (5, 5), "Esc cancels the move");

    // Drag again and release: the local move waits for the answer about the
    // warp on the other map.
    h.pointer_move(from);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(to);
    let _ = h.render();
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    let form = h
        .app()
        .pending_landing_move
        .as_ref()
        .map(|pending| pending.form)
        .expect("asks about the other map's warp");
    assert!(
        h.widgets::<bevel::Label>()
            .into_iter()
            .any(|label| h.ui()[label]
                .caption()
                .contains("1 warp on other maps also lands here. Move it too?")),
        "the question is plain words"
    );
    assert_eq!(
        dest_of(&h, &key, (0, 0)),
        (5, 5),
        "nothing changes before Yes"
    );
    r2_mb_click_form_button(&mut h, form, "Yes");
    let _ = h.render();
    assert_eq!(dest_of(&h, &key, (0, 0)), (7, 6));
    assert_eq!(dest_of(&h, &key, (1, 0)), (8, 6));
    assert_eq!(
        dest_of(&h, &other_key, (2, 2)),
        (7, 6),
        "Yes moves the warp on the other map too"
    );
    assert_eq!(
        dest_of(&h, &other_key, (3, 3)),
        (9, 9),
        "a warp landing elsewhere on the other map stays"
    );
    r2_mb_focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key),
        before_main,
        "one undo moves the local warps back"
    );
    assert_eq!(
        project_map(&h, &other_key),
        before_other,
        "the same undo moves the other map's warp back"
    );

    // No moves only the local group.
    h.pointer_move(from);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(to);
    let _ = h.render();
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    let form = h
        .app()
        .pending_landing_move
        .as_ref()
        .map(|pending| pending.form)
        .expect("asks again");
    r2_mb_click_form_button(&mut h, form, "No");
    let _ = h.render();
    assert_eq!(dest_of(&h, &key, (0, 0)), (7, 6));
    assert_eq!(dest_of(&h, &key, (1, 0)), (8, 6));
    assert_eq!(
        dest_of(&h, &other_key, (2, 2)),
        (5, 5),
        "No leaves the other map's warp alone"
    );
}

#[test]
fn r7_warps_picker_offers_this_warp_or_the_doorway_and_keeps_arrangement() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-doorway-picker") else {
        eprintln!("skipping r7 warps doorway picker test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 12, 12);
    let doc = DocKey::Map(key.clone());
    let dest_key = create_small_map(&mut h, &base_doc, 16, 16);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_warp = |x: i32, y: i32, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(dest_key.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        record
    };
    let records = vec![
        make_warp(1, 1, 6, 6),
        make_warp(2, 1, 6, 6),
        make_warp(3, 1, 7, 6),
        make_warp(4, 1, 7, 6),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    r2_mb_activate(&mut h, &doc);
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc, Tool::Select);
    let (_, _) = center_tile(&mut h, &doc, (1, 1));
    let warp_point = {
        let map = map_doc_at(&h, &doc);
        let rect = h.widget_rect(map.viewport).expect("viewport");
        let (sx, sy) = map.tile_screen_point((1, 1));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(warp_point);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).edit.editing.is_some());
    let pick_button = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette.stamp_coord_pick.expect("pick button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    {
        let (scope, all_radio, this_radio) = {
            let picker = h.app().coord_picker.as_ref().expect("picker");
            (
                picker.warp_scope,
                picker.warp_scope_all.expect("all radio"),
                picker.warp_scope_this.expect("this radio"),
            )
        };
        assert_eq!(
            scope,
            crate::map_edit::warps::WarpDestinationScope::Doorway,
            "the default is all warps of the doorway"
        );
        let all = h.ui()[all_radio].caption().to_owned();
        let this = h.ui()[this_radio].caption().to_owned();
        assert!(
            all.replace('&', "").contains("All 4 warps of this doorway"),
            "{all}"
        );
        assert!(this.replace('&', "").contains("This warp"), "{this}");
    }
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some((9, 9)),
    }));
    let _ = h.render();
    let click_point = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point((9, 9));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(click_point);
    let _ = h.render();
    let form = h
        .app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("return warp prompt");
    r2_mb_click_form_button(&mut h, form, "Create Return Warp");
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("schema");
    let layer = entity_layer_by_role(schema, "warp").expect("warp layer");
    let map = project.map_documents.get(&key).expect("map");
    let dest = |source: (i32, i32)| {
        let record = entity_layer_records(map, &layer.key)
            .iter()
            .find(|record| entity_coord(&layer.fields, record) == Some(source))
            .expect("warp");
        let x = crate::map_edit::record_value_path(record, "to.x")
            .and_then(map_model::value_i32)
            .unwrap_or(0);
        let y = crate::map_edit::record_value_path(record, "to.y")
            .and_then(map_model::value_i32)
            .unwrap_or(0);
        (x, y)
    };
    assert_eq!(dest((1, 1)), (9, 9));
    assert_eq!(dest((2, 1)), (9, 9));
    assert_eq!(
        dest((3, 1)),
        (10, 9),
        "neighboring landings keep their offset"
    );
    assert_eq!(dest((4, 1)), (10, 9));
}

#[test]
fn r7_warps_picker_this_warp_click_changes_one_warp_splits_group_and_undoes_once() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-this-warp") else {
        eprintln!("skipping r7 warps this warp test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 12, 12);
    let doc = DocKey::Map(key.clone());
    let dest_key = create_small_map(&mut h, &base_doc, 16, 16);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_warp = |x: i32, y: i32, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(dest_key.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        record
    };
    let records = vec![
        make_warp(1, 1, 6, 6),
        make_warp(2, 1, 6, 6),
        make_warp(3, 1, 7, 6),
        make_warp(4, 1, 7, 6),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    r2_mb_activate(&mut h, &doc);
    let before_map = project_map(&h, &key);
    let before_dest_map = project_map(&h, &dest_key);
    let before_groups = crate::map_edit::warps::map_warp_groups(
        &h.app().open.as_ref().expect("open").project,
        &schema,
        &key,
        &before_map,
    );
    assert_eq!(
        before_groups.groups().len(),
        1,
        "four warps share one doorway"
    );
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc, Tool::Select);
    let (_, _) = center_tile(&mut h, &doc, (1, 1));
    let warp_point = {
        let map = map_doc_at(&h, &doc);
        let rect = h.widget_rect(map.viewport).expect("viewport");
        let (sx, sy) = map.tile_screen_point((1, 1));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(warp_point);
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).edit.editing.is_some());
    let pick_button = {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        palette.stamp_coord_pick.expect("pick button")
    };
    h.click_widget(pick_button);
    let _ = h.render();
    let (this_radio, all_radio) = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        (
            picker.warp_scope_this.expect("this radio"),
            picker.warp_scope_all.expect("all radio"),
        )
    };
    assert!(
        h.ui()[all_radio].is_checked(),
        "the doorway starts selected"
    );
    h.click_widget(this_radio);
    let _ = h.render();
    assert!(
        h.ui()[this_radio].is_checked() && !h.ui()[all_radio].is_checked(),
        "clicking This warp selects it and clears the doorway"
    );
    assert_eq!(
        h.app().coord_picker.as_ref().expect("picker").warp_scope,
        crate::map_edit::warps::WarpDestinationScope::ThisWarp
    );
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some((9, 9)),
    }));
    let _ = h.render();
    let click_point = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point((9, 9));
        Point::new(rect.x + sx, rect.y + sy)
    };
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    h.click(click_point);
    let _ = h.render();
    let form = h
        .app()
        .pending_return_warp
        .as_ref()
        .map(|pending| pending.form)
        .expect("return warp prompt");
    r2_mb_click_form_button(&mut h, form, "Only This Warp");
    let project = h.app().open.as_ref().expect("open").project.clone();
    let after_map = project.map_documents.get(&key).expect("map");
    let records = entity_layer_records(after_map, &warp_layer.key);
    assert_eq!(records.len(), 4, "no warp added or removed");
    let dest = |record: &Record| {
        let x = crate::map_edit::record_value_path(record, "to.x")
            .and_then(map_model::value_i32)
            .unwrap_or(0);
        let y = crate::map_edit::record_value_path(record, "to.y")
            .and_then(map_model::value_i32)
            .unwrap_or(0);
        (x, y)
    };
    assert_eq!(dest(&records[0]), (9, 9), "the picked warp moves");
    assert_eq!(dest(&records[1]), (6, 6), "the rest of the doorway stays");
    assert_eq!(dest(&records[2]), (7, 6));
    assert_eq!(dest(&records[3]), (7, 6));
    assert_eq!(
        project.map_documents.get(&dest_key),
        Some(&before_dest_map),
        "Only This Warp creates no return warp"
    );
    let after_groups = crate::map_edit::warps::map_warp_groups(&project, &schema, &key, after_map);
    let first_group = after_groups.group_of(0).expect("first warp group");
    let rest_group = after_groups.group_of(1).expect("rest group");
    assert_ne!(
        first_group, rest_group,
        "the edited warp splits from the doorway"
    );
    assert_eq!(after_groups.group_of(2), Some(rest_group));
    assert_eq!(after_groups.group_of(3), Some(rest_group));
    assert_eq!(
        after_groups
            .group(first_group)
            .expect("first group")
            .warps
            .len(),
        1
    );
    assert_eq!(
        after_groups
            .group(rest_group)
            .expect("rest group")
            .warps
            .len(),
        3
    );
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before + 1,
        "the destination change is one undo step"
    );
    r2_mb_focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key),
        before_map,
        "one undo restores the whole doorway"
    );
}

#[test]
fn r7_warps_new_destination_button_picker_from_this_map_and_brush_click() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-new-dest") else {
        eprintln!("skipping r7 warps new destination test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 10, 10);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    r2_mb_activate(&mut h, &doc);
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc, Tool::Brush);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: warp_layer.key.clone(),
            path: "to.map".into(),
            value: RefValue::None,
        },
    );
    // One clear button names the landing tile picker.
    let pick_button = h
        .app()
        .palette_dock
        .as_ref()
        .expect("palette")
        .stamp_coord_pick
        .expect("pick button");
    assert_eq!(
        h.ui()[pick_button].caption(),
        "Pick Landing Tile\u{2026}",
        "the warp form has the Pick Landing Tile button"
    );
    // The picker starts on this map even after another map was picked before.
    h.click_widget(pick_button);
    let _ = h.render();
    let base_index = h
        .app()
        .coord_picker
        .as_ref()
        .expect("picker")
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
    h.click_widget(pick_button);
    let _ = h.render();
    assert_eq!(
        h.app()
            .coord_picker
            .as_ref()
            .map(|picker| picker.map_key.clone()),
        Some(key.clone()),
        "the picker starts on this map"
    );
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::Result(
        bevel::ModalResult::Cancel,
    )));
    let _ = h.render();
    // With no destination yet, a brush click opens the picker instead of
    // placing an invalid warp.
    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.click(point);
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_some(),
        "a brush click with no destination opens the picker"
    );
    let project_now = h.app().open.as_ref().expect("open").project.clone();
    assert!(
        entity_layer_records(
            project_now.map_documents.get(&key).expect("map"),
            &warp_layer.key
        )
        .iter()
        .all(|record| entity_coord(&warp_layer.fields, record) != Some((2, 2))),
        "no invalid warp was painted"
    );
    h.send(Msg::CoordPicker(crate::msg::CoordPickerMsg::CenterOn {
        tile: Some((4, 4)),
    }));
    let _ = h.render();
    let pick_point = {
        let picker = h.app().coord_picker.as_ref().expect("picker");
        let rect = h
            .widget_rect(picker.map_view.viewport)
            .expect("picker viewport");
        let (sx, sy) = picker.map_view.tile_screen_point((4, 4));
        Point::new(rect.x + sx, rect.y + sy)
    };
    h.click(pick_point);
    let _ = h.render();
    assert!(
        h.app().coord_picker.is_none(),
        "the picker closes after picking"
    );
    {
        let state = map_doc_at(&h, &doc);
        assert_eq!(state.edit.tool, Tool::Brush, "the brush stays active");
        let stamp = state.edit.stamp(&warp_layer.key).expect("warp stamp");
        let record = stamp.selected_record().expect("stamp record");
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.map"),
            Some(&Value::Ref(RefValue::Key(key.clone())))
        );
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.x"),
            Some(&Value::Int(4))
        );
        assert_eq!(
            crate::map_edit::record_value_path(record, "to.y"),
            Some(&Value::Int(4))
        );
    }
    // Now the brush paints the warp with that destination.
    let (point, _) = center_tile(&mut h, &doc, (2, 2));
    h.click(point);
    let _ = h.render();
    let project_now = h.app().open.as_ref().expect("open").project.clone();
    let map = project_now.map_documents.get(&key).expect("map");
    let painted = entity_layer_records(map, &warp_layer.key)
        .iter()
        .find(|record| entity_coord(&warp_layer.fields, record) == Some((2, 2)))
        .expect("painted warp");
    assert_eq!(
        crate::map_edit::record_value_path(painted, "to.x"),
        Some(&Value::Int(4))
    );
}

#[test]
fn r7_warps_entity_list_sorts_by_destination_landing_and_hover_lights_group() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-warps-entity-list") else {
        eprintln!("skipping r7 warps entity list test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 10, 10);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let make_named = |h: &mut Harness<App>, name: &str| -> Key {
        let project = h.app().open.as_ref().expect("open").project.clone();
        let command =
            edit::create_named_map_command(&project, name, 12, 12).expect("named map command");
        let Command::CreateMap { key, .. } = &command else {
            panic!("CreateMap");
        };
        let key = key.clone();
        h.send(Msg::Command(CommandMsg::Apply {
            doc: base_doc.clone(),
            command,
            coalesce: false,
        }));
        let _ = h.render();
        key
    };
    let beta = make_named(&mut h, "Beta Store");
    let alpha = make_named(&mut h, "Alpha Cave");
    r2_mb_activate(&mut h, &doc);
    let make_warp = |x: i32, y: i32, dest: &Key, dx: i32, dy: i32| {
        let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
        map_model::set_entity_coord(&warp_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.map",
            Value::Ref(RefValue::Key(dest.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.x",
            Value::Int(i64::from(dx)),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &warp_layer.fields,
            "to.y",
            Value::Int(i64::from(dy)),
        );
        record
    };
    let records = vec![
        make_warp(3, 3, &beta, 5, 5),
        make_warp(4, 4, &alpha, 2, 2),
        make_warp(2, 2, &alpha, 1, 1),
        // A neighbouring doorway pair to Alpha at the same landing tile.
        make_warp(3, 2, &alpha, 1, 1),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open").project.clone();
    let map = project.map_documents.get(&key).expect("map").clone();
    let rows = crate::map_edit::entity_list::collect_entities(&project, &key, &map, &schema);
    let warp_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.layer_key == warp_layer.key)
        .map(|row| {
            let record = &entity_layer_records(&map, &warp_layer.key)[row.first_index];
            (
                entity_coord(&warp_layer.fields, record).expect("source"),
                crate::map_edit::record_value_path(record, "to.map").cloned(),
                (
                    crate::map_edit::record_value_path(record, "to.x")
                        .and_then(map_model::value_i32)
                        .unwrap_or(0),
                    crate::map_edit::record_value_path(record, "to.y")
                        .and_then(map_model::value_i32)
                        .unwrap_or(0),
                ),
            )
        })
        .collect();
    assert_eq!(warp_rows.len(), 4);
    let alpha_key = Value::Ref(RefValue::Key(alpha.clone()));
    let beta_key = Value::Ref(RefValue::Key(beta.clone()));
    // Alpha rows first, ordered by landing tile; then Beta.
    assert_eq!(warp_rows[0].1.as_ref(), Some(&alpha_key));
    assert_eq!(warp_rows[0].2, (1, 1));
    assert_eq!(warp_rows[1].2, (1, 1), "same landing tiles stand together");
    assert_eq!(warp_rows[2].1.as_ref(), Some(&alpha_key));
    assert_eq!(warp_rows[2].2, (2, 2));
    assert_eq!(warp_rows[3].1.as_ref(), Some(&beta_key));
    assert_eq!(warp_rows[3].2, (5, 5));

    // Pointing at a warp row lights up its group on the map.
    let (_, rect) = center_tile(&mut h, &doc, (2, 2));
    let _ = rect;
    let (tree, panel) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.tree, dock.panel)
    };
    h.ui().activate_panel(panel);
    let _ = h.render();
    let row_index = rows
        .iter()
        .position(|row| row.layer_key == warp_layer.key && row.coord == Some((2, 2)))
        .expect("row for doorway warp");
    let node = h.ui()[tree].find(&rows[row_index].key).expect("row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("row point");
    h.pointer_move(point);
    let _ = h.render();
    let fill_at = |h: &mut Harness<App>, tile: (i32, i32)| -> bool {
        let viewport = map_doc_at(h, &doc).viewport;
        let origin = eostudio_render::map::tile_to_view((0, 0), tile);
        h.ui()[viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .any(|sprite| {
                sprite.dst == origin
                    && (eostudio_render::map::WARP_FILL_LOCAL_MARKER
                        ..=eostudio_render::map::WARP_FILL_OTHER_MARKER)
                        .contains(&sprite.src.id)
            })
    };
    assert!(
        fill_at(&mut h, (2, 2)) && fill_at(&mut h, (3, 2)),
        "pointing at a row lights up the whole group on the map"
    );
    assert!(!fill_at(&mut h, (4, 4)), "other groups stay quiet");
}

#[test]
fn r7_map_overlay_opacity_defaults_are_lower() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-opacity") else {
        eprintln!("skipping r7 opacity test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let spec_layer = map_schema
        .grid_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC))
        .expect("spec layer")
        .key
        .clone();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapGridTiles {
            key: key.clone(),
            layer: spec_layer.clone(),
            changes: vec![(1, 1, None, Some(Value::Int(9)))],
        },
        coalesce: false,
    }));
    let _ = h.render();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Grid(spec_layer),
            visible: true,
        },
    );
    let _ = h.render();
    let viewport = map_doc_at(&h, &doc).viewport;
    let scene = h.ui()[viewport].renderer().scene();
    let spec_alpha = scene
        .sprites
        .iter()
        .find(|sprite| {
            sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                && (eostudio_render::map::SPEC_MARKER_BASE
                    ..eostudio_render::map::SPEC_MARKER_BASE + 256)
                    .contains(&sprite.src.id)
        })
        .and_then(|sprite| match sprite.blend {
            eostudio_render::Blend::Alpha(alpha) => Some(alpha),
            _ => None,
        })
        .expect("spec overlay uses alpha");
    assert!(
        spec_alpha <= 90,
        "default Specs opacity is about 35 percent: alpha {spec_alpha}"
    );

    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let mut warp = map_model::entity_record(&schema, &warp_layer.key, &[]);
    map_model::set_entity_coord(&warp_layer, &mut warp, 2, 2);
    crate::map_edit::set_record_value_path(
        &mut warp,
        &warp_layer.fields,
        "to.map",
        Value::Ref(RefValue::Key(base_map.clone())),
    );
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: vec![warp],
        },
        coalesce: false,
    }));
    let _ = h.render();
    let viewport = map_doc_at(&h, &doc).viewport;
    let scene = h.ui()[viewport].renderer().scene();
    let marker_alpha = scene
        .sprites
        .iter()
        .find(|sprite| {
            sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                && (eostudio_render::map::WARP_LOCAL_MARKER
                    ..=eostudio_render::map::WARP_INVALID_MARKER)
                    .contains(&sprite.src.id)
        })
        .map(|sprite| match sprite.blend {
            eostudio_render::Blend::Alpha(alpha) => Some(alpha),
            _ => None,
        })
        .expect("warp marker sprite");
    assert_eq!(
        marker_alpha,
        Some(179),
        "default Markers opacity is about 70 percent (round(0.70 * 255) = 179)"
    );
}
#[test]
fn r7_map_opacity_sliders_boost_settings_and_double_click() {
    let Some((temp, _hooks, mut h, base_map)) = open_fixture("r7-opacity-sliders") else {
        eprintln!("skipping r7 opacity slider test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema");
    let spec_layer = map_schema
        .grid_layers
        .iter()
        .find(|layer| layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC))
        .expect("spec layer")
        .key
        .clone();
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapGridTiles {
            key: key.clone(),
            layer: spec_layer.clone(),
            changes: vec![(1, 1, None, Some(Value::Int(9)))],
        },
        coalesce: false,
    }));
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    let mut warp = map_model::entity_record(&schema, &warp_layer.key, &[]);
    map_model::set_entity_coord(&warp_layer, &mut warp, 2, 2);
    crate::map_edit::set_record_value_path(
        &mut warp,
        &warp_layer.fields,
        "to.map",
        Value::Ref(RefValue::Key(base_map.clone())),
    );
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: warp_layer.key.clone(),
            old: Vec::new(),
            new: vec![warp],
        },
        coalesce: false,
    }));
    let _ = h.render();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Grid(spec_layer.clone()),
            visible: true,
        },
    );
    let _ = h.render();
    let (spec_slider, marker_slider) = {
        let layers = map_doc_at(&h, &doc).layers_ui.as_ref().expect("layers");
        (layers.spec_slider, layers.marker_slider)
    };
    assert_eq!(h.ui()[spec_slider].get_position(), 35);
    assert_eq!(h.ui()[marker_slider].get_position(), 70);
    assert_eq!(map_doc_at(&h, &doc).spec_opacity, 35);
    assert_eq!(map_doc_at(&h, &doc).marker_opacity, 70);

    let spec_alpha = |h: &mut Harness<App>| {
        let viewport = map_doc_at(h, &doc).viewport;
        h.ui()[viewport]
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
                eostudio_render::Blend::Alpha(alpha) => Some(alpha),
                _ => None,
            })
            .expect("spec overlay sprite")
    };
    let marker_blend = |h: &mut Harness<App>| {
        let viewport = map_doc_at(h, &doc).viewport;
        h.ui()[viewport]
            .renderer()
            .scene()
            .sprites
            .iter()
            .find(|sprite| {
                sprite.src.gfx == eostudio_render::map::EDITOR_MARKER_GFX
                    && (eostudio_render::map::WARP_LOCAL_MARKER
                        ..=eostudio_render::map::WARP_INVALID_MARKER)
                        .contains(&sprite.src.id)
            })
            .map(|sprite| sprite.blend)
            .expect("warp marker sprite")
    };

    // Lowering the Specs slider changes the map immediately and persists in
    // the user settings (not the project).
    h.send(Msg::Map(MapMsg::SetOpacity {
        doc: doc.clone(),
        spec: Some(80),
        marker: None,
    }));
    let _ = h.render();
    assert_eq!(map_doc_at(&h, &doc).spec_opacity, 80);
    assert_eq!(
        spec_alpha(&mut h),
        eostudio_render::map::opacity_to_alpha(80),
        "the spec overlay follows the slider"
    );
    let saved = crate::settings::Settings::load();
    assert_eq!(saved.map_view.spec_opacity, 80);
    assert_eq!(saved.map_view.marker_opacity, 70);
    let settings_text =
        fs::read_to_string(temp.path.join("config").join("settings.toml")).expect("settings file");
    assert!(
        settings_text.contains("spec_opacity = 80"),
        "opacity is stored in the user's settings file: {settings_text}"
    );
    let manifest_text =
        fs::read_to_string(temp.path.join("project").join("eostudio.toml")).expect("manifest");
    assert!(
        !manifest_text.contains("opacity"),
        "opacity lives in user settings, not the project"
    );
    assert_eq!(h.ui()[spec_slider].get_position(), 80);

    // While Specs is the active layer the overlay is somewhat stronger but
    // still follows the slider.
    let inactive_alpha = spec_alpha(&mut h);
    send_layer(&mut h, &doc, LayerId::Grid(spec_layer.clone()));
    let _ = h.render();
    let active_alpha = spec_alpha(&mut h);
    assert!(
        active_alpha > inactive_alpha,
        "active Specs layer is somewhat stronger: {inactive_alpha} -> {active_alpha}"
    );
    assert_eq!(
        active_alpha,
        eostudio_render::map::opacity_to_alpha(eostudio_render::map::effective_spec_opacity(
            80, true
        ))
    );
    h.send(Msg::Map(MapMsg::SetOpacity {
        doc: doc.clone(),
        spec: Some(20),
        marker: None,
    }));
    let _ = h.render();
    assert!(
        spec_alpha(&mut h) < active_alpha,
        "active Specs still follows the slider"
    );
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    let _ = h.render();

    // Markers follow their slider: default 70%, then 100% keyed, then 50%.
    assert_eq!(
        marker_blend(&mut h),
        eostudio_render::Blend::Alpha(eostudio_render::map::opacity_to_alpha(70))
    );
    h.send(Msg::Map(MapMsg::SetOpacity {
        doc: doc.clone(),
        spec: None,
        marker: Some(100),
    }));
    let _ = h.render();
    assert_eq!(marker_blend(&mut h), eostudio_render::Blend::Keyed);
    h.send(Msg::Map(MapMsg::SetOpacity {
        doc: doc.clone(),
        spec: None,
        marker: Some(50),
    }));
    let _ = h.render();
    assert_eq!(
        marker_blend(&mut h),
        eostudio_render::Blend::Alpha(eostudio_render::map::opacity_to_alpha(50))
    );

    // Dragging the Specs slider updates the map live.
    let rect = h.widget_rect(spec_slider).expect("spec slider visible");
    let from = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    let to = Point::new(rect.right() - 3, rect.y + rect.height / 2);
    h.drag(from, to);
    let _ = h.render();
    let dragged = map_doc_at(&h, &doc).spec_opacity;
    assert!(
        dragged > 20,
        "dragging the slider right raises opacity: {dragged}"
    );
    assert_eq!(h.app().settings.map_view.spec_opacity, dragged);

    // Double-clicking a slider resets it to the default.
    h.double_click(Point::new(
        rect.x + rect.width / 2,
        rect.y + rect.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).spec_opacity,
        35,
        "double-click resets Specs to 35%"
    );
    assert_eq!(h.ui()[spec_slider].get_position(), 35);
    let marker_rect = h.widget_rect(marker_slider).expect("marker slider visible");
    h.double_click(Point::new(
        marker_rect.x + marker_rect.width / 2,
        marker_rect.y + marker_rect.height / 2,
    ));
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).marker_opacity,
        70,
        "double-click resets Markers to 70%"
    );
}
#[test]
fn r7_entity_list_click_loads_brush_without_editing() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r7-entity-click") else {
        eprintln!("skipping r7 entity list click test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 12, 12);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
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
    let make_spawn = |x: i32, y: i32, npc: &Key, amount: i64| {
        let mut record = map_model::entity_record(&schema, &npc_layer.key, &[]);
        map_model::set_entity_coord(&npc_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &npc_layer.fields,
            "npc",
            Value::Ref(RefValue::Key(npc.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &npc_layer.fields,
            "amount",
            Value::Int(amount),
        );
        record
    };
    let records = vec![
        make_spawn(2, 2, &npc_keys[0], 1),
        make_spawn(6, 4, &npc_keys[1], 2),
        make_spawn(8, 8, &npc_keys[0], 3),
        make_spawn(8, 8, &npc_keys[1], 4),
    ];
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: key.clone(),
            layer: npc_layer.key.clone(),
            old: Vec::new(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    let (tree, panel) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.tree, dock.panel)
    };
    h.ui().activate_panel(panel);
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open").project.clone();
    let map = project.map_documents.get(&key).expect("map").clone();
    let rows = crate::map_edit::entity_list::collect_entities(&project, &key, &map, &schema);
    let first = rows
        .iter()
        .find(|row| row.coord == Some((2, 2)))
        .expect("first NPC row");
    let second = rows
        .iter()
        .find(|row| row.coord == Some((6, 4)))
        .expect("second NPC row");
    let stack = rows
        .iter()
        .find(|row| row.coord == Some((8, 8)))
        .expect("stack row");
    assert_eq!(stack.members.len(), 2, "the two records on (8, 8) group");

    // Single click loads the brush panel, activates the layer, scrolls/reveals
    // the tile, and changes no map data; the Eraser becomes Brush.
    send_tool(&mut h, &doc, Tool::Eraser);
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some((2, 2)),
    }));
    let _ = h.render();
    {
        let map_doc = map_doc_at(&h, &doc);
        let rect = h.widget_rect(map_doc.viewport).expect("viewport");
        let (sx, sy) = map_doc.tile_screen_point((6, 4));
        h.pointer_move(Point::new(rect.x + sx, rect.y + sy));
    }
    let _ = h.render();
    let stale_tile_text = map_doc::describe_tile(&project, &map, (6, 4));
    assert_eq!(
        map_doc_at(&h, &doc).status_full_context,
        stale_tile_text,
        "hover shows the tile under the pointer before the jump"
    );
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    let map_before = project_map(&h, &key);
    let node = h.ui()[tree].find(&first.key).expect("first row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("first row point");
    h.click(point);
    let _ = h.render();
    {
        let state = map_doc_at(&h, &doc);
        assert!(
            state.edit.editing.is_none(),
            "clicking an Entity List row loads the brush, not in-place editing"
        );
        assert_eq!(
            state.edit.active_layer,
            LayerId::Entity(npc_layer.key.clone()),
            "the entity's layer becomes active"
        );
        assert_eq!(
            state.edit.tool,
            Tool::Brush,
            "the Eraser would delete on the next click, so it becomes Brush"
        );
        let stamp = state
            .edit
            .stamp(&npc_layer.key)
            .expect("brush stamp loaded");
        assert_eq!(
            stamp.records[0].get("npc"),
            Some(&Value::Ref(RefValue::Key(npc_keys[0].clone())))
        );
        assert_eq!(stamp.records[0].get("amount"), Some(&Value::Int(1)));
        assert_eq!(state.highlight, Some((2, 2)), "the tile is marked");
        assert_eq!(
            state.status_full_context,
            map_doc::describe_tile(&project, &map, (2, 2)),
            "after the jump the status text describes the marked tile"
        );
        assert!(
            h.ui().focused() == Some(tree.id()),
            "focus stays in the Entity List after the click"
        );
    }
    assert_eq!(project_map(&h, &key), map_before, "the map is not changed");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before,
        "nothing goes on the undo stack"
    );

    // Fill stays Fill, while the copy command and the eye dropper turn the
    // Eraser into Brush too (all three share the same loader).
    send_tool(&mut h, &doc, Tool::Fill);
    let node = h.ui()[tree].find(&first.key).expect("first row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("first row point");
    h.click(point);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.tool,
        Tool::Fill,
        "Fill stays active after loading an entity"
    );

    send_tool(&mut h, &doc, Tool::Eraser);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::CopyLayer {
            tile: (2, 2),
            layer: LayerId::Entity(npc_layer.key.clone()),
        },
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.tool,
        Tool::Brush,
        "Copy <layer> with Eraser active becomes Brush"
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetActiveLayer(LayerId::Entity(npc_layer.key.clone())),
    );
    send_tool(&mut h, &doc, Tool::EyeDropper);
    click_tile(&mut h, &doc, (2, 2));
    assert_eq!(
        map_doc_at(&h, &doc).edit.tool,
        Tool::Brush,
        "the Eye Dropper becomes Brush after picking"
    );

    // A tool that cannot paint entities switches to Brush.
    h.ui().activate_panel(panel);
    let _ = h.render();
    send_tool(&mut h, &doc, Tool::Select);
    let node = h.ui()[tree].find(&second.key).expect("second row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("second row point");
    h.click(point);
    let _ = h.render();
    {
        let state = map_doc_at(&h, &doc);
        assert_eq!(
            state.edit.tool,
            Tool::Brush,
            "Select cannot paint entities, so the tool switches to Brush"
        );
        assert!(state.edit.editing.is_none());
        let stamp = state
            .edit
            .stamp(&npc_layer.key)
            .expect("brush stamp loaded");
        assert_eq!(
            stamp.records[0].get("npc"),
            Some(&Value::Ref(RefValue::Key(npc_keys[1].clone())))
        );
        assert_eq!(stamp.records[0].get("amount"), Some(&Value::Int(2)));
    }

    // Keyboard up/down moves to the next entity with the same effect while
    // focus stays in the list.
    assert!(
        h.ui().focused() == Some(tree.id()),
        "focus stays in the list after switching to Brush"
    );
    let map_before = project_map(&h, &key);
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();
    h.press_key(BevelKey::Up, Modifiers::NONE);
    let _ = h.render();
    {
        let state = map_doc_at(&h, &doc);
        let stamp = state
            .edit
            .stamp(&npc_layer.key)
            .expect("brush stamp after keyboard move");
        assert_eq!(
            stamp.records[0].get("npc"),
            Some(&Value::Ref(RefValue::Key(npc_keys[0].clone()))),
            "Up moves to the previous entity and loads its values"
        );
        assert!(state.edit.editing.is_none());
        assert_eq!(state.edit.tool, Tool::Brush);
        assert_eq!(state.highlight, Some((2, 2)));
        assert!(h.ui().focused() == Some(tree.id()));
    }
    assert_eq!(project_map(&h, &key), map_before);
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before
    );

    // Painting after the pick places a copy and leaves the clicked entity as
    // it was.
    let (paint_point, _) = center_tile(&mut h, &doc, (4, 4));
    let _ = h.render();
    h.click(paint_point);
    let _ = h.render();
    let map_after = project_map(&h, &key);
    let layer_def = schema.entity_layer(&npc_layer.key).expect("layer");
    let copied = map_model::entity_cell_records(&map_after, layer_def, 4, 4);
    assert_eq!(copied.len(), 1, "painting places a copy");
    assert_eq!(
        copied[0].get("npc"),
        Some(&Value::Ref(RefValue::Key(npc_keys[0].clone())))
    );
    assert_eq!(copied[0].get("amount"), Some(&Value::Int(1)));
    let original = map_model::entity_cell_records(&map_after, layer_def, 2, 2);
    assert_eq!(original.len(), 1, "the clicked entity stays in place");
    assert_eq!(
        original[0].get("amount"),
        Some(&Value::Int(1)),
        "the clicked entity is not modified"
    );

    // Scrolling only happens when the tile is not comfortably inside the view
    // (at least 3 tiles from every border).
    send_tool(&mut h, &doc, Tool::Brush);
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some((2, 2)),
    }));
    let _ = h.render();
    let comfortable_camera = map_doc_at(&h, &doc).camera;
    let node = h.ui()[tree].find(&first.key).expect("first row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("first row point");
    h.click(point);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).camera,
        comfortable_camera,
        "a comfortably visible entity keeps the camera"
    );
    let mut near_edge = None;
    for offset in 3..=15 {
        h.send(Msg::Map(MapMsg::CenterOn {
            doc: doc.clone(),
            tile: Some((2 + offset, 2)),
        }));
        let _ = h.render();
        let state = map_doc_at(&h, &doc);
        if map_doc::tile_in_view(state, (2, 2)) && !map_doc::tile_comfortably_in_view(state, (2, 2))
        {
            near_edge = Some((2 + offset, 2));
            break;
        }
    }
    let near_edge = near_edge.expect("a view where (2, 2) is near the border");
    let camera_before = map_doc_at(&h, &doc).camera;
    let node = h.ui()[tree].find(&first.key).expect("first row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("first row point");
    h.click(point);
    let _ = h.render();
    {
        let state = map_doc_at(&h, &doc);
        assert_ne!(
            state.camera, camera_before,
            "an entity within 3 tiles of the border scrolls the view"
        );
        let expected_center = map_doc::camera_for_center(state.viewport_size, (2, 2), state.zoom);
        assert_eq!(
            state.camera, expected_center,
            "the view centers on the clicked tile"
        );
    }
    let _ = near_edge;

    // The small +/- box on a stack only opens and closes it; it does not load
    // or change the brush stamp.
    send_tool(&mut h, &doc, Tool::Brush);
    let layer_before = map_doc_at(&h, &doc).edit.active_layer.clone();
    let stamp_before = map_doc_at(&h, &doc)
        .edit
        .stamp(&npc_layer.key)
        .map(|stamp| stamp.records.clone());
    let node = h.ui()[tree].find(&stack.key).expect("stack row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("stack row point");
    let tree_rect = h.widget_rect(tree).expect("tree rect");
    let box_point = Point::new(tree_rect.x + 8, point.y);
    h.click(box_point);
    let _ = h.render();
    assert!(
        h.app()
            .entity_list_dock
            .as_ref()
            .expect("dock")
            .expanded
            .contains(&stack.key),
        "clicking the stack +/- box opens the stack"
    );
    {
        let state = map_doc_at(&h, &doc);
        assert!(state.edit.editing.is_none(), "+/- does not edit an entity");
        assert_eq!(
            state.edit.active_layer, layer_before,
            "+/- keeps the active layer"
        );
        assert_eq!(
            state
                .edit
                .stamp(&npc_layer.key)
                .map(|stamp| stamp.records.clone()),
            stamp_before,
            "+/- keeps the brush stamp unchanged"
        );
    }
    let node = h.ui()[tree].find(&stack.key).expect("stack row reopened");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("stack row point");
    h.click(Point::new(tree_rect.x + 8, point.y));
    let _ = h.render();
    assert!(
        !h.app()
            .entity_list_dock
            .as_ref()
            .expect("dock")
            .expanded
            .contains(&stack.key),
        "clicking the stack minus box closes the stack"
    );
    assert_eq!(
        map_doc_at(&h, &doc)
            .edit
            .stamp(&npc_layer.key)
            .map(|stamp| stamp.records.clone()),
        stamp_before,
        "closing via -/+ still keeps the brush stamp unchanged"
    );

    // A stack group row only opens and closes; it does not pick an entity.
    let node = h.ui()[tree].find(&stack.key).expect("stack row node");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("stack row point");
    h.click(point);
    let _ = h.render();
    let expanded = h
        .app()
        .entity_list_dock
        .as_ref()
        .expect("dock")
        .expanded
        .clone();
    assert!(
        expanded.contains(&stack.key),
        "clicking the group row opens it"
    );
    assert!(
        map_doc_at(&h, &doc).edit.editing.is_none(),
        "a group click does not load or edit an entity"
    );
    // A member row loads that member's values into the brush stack.
    let member_key = stack
        .members
        .iter()
        .find(|member| member.index == 3)
        .expect("second stack member")
        .key
        .clone();
    let member_node = h.ui()[tree].find(&member_key).expect("stack member node");
    if let Some(point) = fb2_tree_node_point(&mut h, tree, member_node) {
        h.click(point);
        let _ = h.render();
        let state = map_doc_at(&h, &doc);
        let stamp = state.edit.stamp(&npc_layer.key).expect("stack brush stamp");
        assert_eq!(
            stamp.selected, 1,
            "clicking a stack member selects its entry in the brush form"
        );
        assert_eq!(stamp.records.len(), 2);
    }
    let node = h.ui()[tree].find(&stack.key).expect("stack row reopened");
    let point = fb2_tree_node_point(&mut h, tree, node).expect("stack row point");
    h.click(point);
    let _ = h.render();
    assert!(
        !h.app()
            .entity_list_dock
            .as_ref()
            .expect("dock")
            .expanded
            .contains(&stack.key),
        "clicking the group row again closes it"
    );

    // Double-click still opens the record editor.
    let node = h.ui()[tree].find(&first.key).expect("first row node");
    if let Some(point) = fb2_tree_node_point(&mut h, tree, node) {
        h.double_click(point);
        let _ = h.render();
        let _ = h.render();
        let expected = DocKey::Record {
            table: "npcs".to_owned(),
            key: npc_keys[0].clone(),
        };
        assert!(
            h.app()
                .documents
                .iter()
                .any(|document| document.key == expected && document.open),
            "double-clicking an Entity List row still opens its record"
        );
    }
}

#[test]
#[ignore = "writes the r7-map review screenshots to target/review"]
fn r7_map_review_screenshots() {
    for (width, height, label) in [(1024, 768, "1024x768"), (1920, 1080, "1920x1080")] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r7-map-review-{label}"), width, height)
        else {
            eprintln!("skipping r7 map review screenshots: test data missing");
            return;
        };
        let schema = project.map_schema().expect("maps schema").clone();
        let map_key = find_town_map(&project)
            .or_else(|| find_map_with_ground(&project))
            .expect("a map with ground");
        let doc = m47_v1_open_map(&mut h, &map_key);
        let _ = h.render();
        let center = map_doc_at(&h, &doc).center;
        let map = project.map_documents.get(&map_key).expect("map").clone();
        let width_tiles = map_model::map_width(&map, &schema);
        let height_tiles = map_model::map_height(&map, &schema);
        let other_maps: Vec<Key> = project
            .map_documents
            .keys()
            .filter(|key| *key != &map_key)
            .take(4)
            .cloned()
            .collect();
        assert!(
            other_maps.len() >= 2,
            "need destination maps for warp colors"
        );
        let warp_layer = entity_layer_by_role(&schema, "warp")
            .expect("warp layer")
            .clone();
        let make_warp = |x: i32, y: i32, dest: Option<&Key>, dx: i32, dy: i32| {
            let mut record = map_model::entity_record(&schema, &warp_layer.key, &[]);
            map_model::set_entity_coord(&warp_layer, &mut record, x, y);
            if let Some(dest) = dest {
                crate::map_edit::set_record_value_path(
                    &mut record,
                    &warp_layer.fields,
                    "to.map",
                    Value::Ref(RefValue::Key(dest.clone())),
                );
                crate::map_edit::set_record_value_path(
                    &mut record,
                    &warp_layer.fields,
                    "to.x",
                    Value::Int(i64::from(dx)),
                );
                crate::map_edit::set_record_value_path(
                    &mut record,
                    &warp_layer.fields,
                    "to.y",
                    Value::Int(i64::from(dy)),
                );
            }
            record
        };
        let inside_landing = (center.0 + 3, center.1 + 3);
        let far_landing = (width_tiles, height_tiles);
        let mut warps: Vec<eostudio_core::record::Record> = map
            .entity_layers
            .get(&warp_layer.key)
            .cloned()
            .unwrap_or_default();
        warps.extend([
            make_warp(center.0 - 4, center.1 - 2, Some(&other_maps[0]), 4, 5),
            make_warp(center.0 - 3, center.1 - 2, Some(&other_maps[0]), 6, 7),
            make_warp(center.0 - 2, center.1 - 2, Some(&other_maps[1]), 8, 9),
            make_warp(
                center.0 - 1,
                center.1 - 2,
                other_maps.get(2).or(Some(&other_maps[1])),
                2,
                3,
            ),
            make_warp(
                center.0,
                center.1 - 2,
                Some(&map_key),
                inside_landing.0,
                inside_landing.1,
            ),
            make_warp(
                center.0 + 1,
                center.1 - 2,
                Some(&map_key),
                inside_landing.0 + 1,
                inside_landing.1,
            ),
            make_warp(center.0 + 2, center.1 - 2, None, 0, 0),
            make_warp(
                center.0 + 3,
                center.1 - 2,
                Some(&map_key),
                far_landing.0,
                far_landing.1,
            ),
            make_warp(center.0 + 4, center.1 - 2, Some(&other_maps[0]), 1, 1),
        ]);
        h.send(Msg::Command(CommandMsg::Apply {
            doc: doc.clone(),
            command: Command::SetMapEntityTiles {
                key: map_key.clone(),
                layer: warp_layer.key.clone(),
                old: map
                    .entity_layers
                    .get(&warp_layer.key)
                    .cloned()
                    .unwrap_or_default(),
                new: warps,
            },
            coalesce: false,
        }));
        // An NPC spawn to click in the Entity List.
        if let Some(npc_key) = project
            .tables
            .get("npcs")
            .and_then(|table| table.keys().next().cloned())
        {
            let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
                .expect("npc layer")
                .clone();
            let mut npc = map_model::entity_record(&schema, &npc_layer.key, &[]);
            map_model::set_entity_coord(&npc_layer, &mut npc, center.0 + 2, center.1 + 2);
            crate::map_edit::set_record_value_path(
                &mut npc,
                &npc_layer.fields,
                "npc",
                Value::Ref(RefValue::Key(npc_key)),
            );
            let old_npcs = map
                .entity_layers
                .get(&npc_layer.key)
                .cloned()
                .unwrap_or_default();
            let mut all_npcs = old_npcs.clone();
            all_npcs.push(npc);
            h.send(Msg::Command(CommandMsg::Apply {
                doc: doc.clone(),
                command: Command::SetMapEntityTiles {
                    key: map_key.clone(),
                    layer: npc_layer.key.clone(),
                    old: old_npcs,
                    new: all_npcs,
                },
                coalesce: false,
            }));
        }
        // Several spec tiles near the view center for the opacity screenshots.
        let spec_layer_key = schema
            .map
            .as_ref()
            .and_then(|map_schema| {
                map_schema.grid_layers.iter().find(|layer| {
                    layer.role.as_deref() == Some(eostudio_core::schema::GRID_LAYER_ROLE_SPEC)
                })
            })
            .expect("spec layer")
            .key
            .clone();
        let spec_values = [0i64, 1, 9, 16, 19, 28, 29, 30, 32, 33, 34, 35, 36];
        let changes: Vec<(i32, i32, Option<Value>, Option<Value>)> = spec_values
            .iter()
            .enumerate()
            .map(|(index, value)| {
                let x = center.0 - 4 + index as i32;
                let y = center.1 + 2 + (index as i32 % 2);
                let old = map_model::grid_cell(&map, &spec_layer_key, x, y);
                (x, y, old, Some(Value::Int(*value)))
            })
            .collect();
        h.send(Msg::Command(CommandMsg::Apply {
            doc: doc.clone(),
            command: Command::SetMapGridTiles {
                key: map_key.clone(),
                layer: spec_layer_key.clone(),
                changes,
            },
            coalesce: false,
        }));
        let _ = h.render();
        let _ = h.render();
        let point_for = |h: &Harness<App>, tile: (i32, i32)| {
            let map_doc = map_doc_at(h, &doc);
            let rect = h.widget_rect(map_doc.viewport).expect("viewport");
            let (sx, sy) = map_doc.tile_screen_point(tile);
            Point::new(rect.x + sx, rect.y + sy)
        };

        // Warp colors with several destinations.
        h.pointer_move(point_for(&h, center));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r7-map-warps-{label}.png"));

        // Hover a local warp landing inside the view.
        h.pointer_move(point_for(&h, (center.0, center.1 - 2)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r7-map-hover-inside-{label}.png"));

        // Hover a local warp landing outside the view (distance + border arrow).
        h.pointer_move(point_for(&h, (center.0 + 3, center.1 - 2)));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r7-map-hover-outside-{label}.png"));

        // Specs at default 35% and at 100%.
        h.pointer_move(point_for(&h, center));
        h.send(Msg::Map(MapMsg::SetOpacity {
            doc: doc.clone(),
            spec: Some(35),
            marker: Some(70),
        }));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::ToggleLayerVisibility {
                layer: LayerId::Grid(spec_layer_key.clone()),
                visible: true,
            },
        );
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r7-map-specs-default-{label}.png"));
        h.send(Msg::Map(MapMsg::SetOpacity {
            doc: doc.clone(),
            spec: Some(100),
            marker: Some(70),
        }));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r7-map-specs-100-{label}.png"));

        // Entity List after clicking a row (selected, focused, tile marked).
        let (tree, panel) = {
            let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
            (dock.tree, dock.panel)
        };
        h.ui().activate_panel(panel);
        let _ = h.render();
        let project_now = h.app().open.as_ref().expect("open").project.clone();
        let map_now = project_now
            .map_documents
            .get(&map_key)
            .expect("map")
            .clone();
        let rows = crate::map_edit::entity_list::collect_entities(
            &project_now,
            &map_key,
            &map_now,
            &schema,
        );
        if let Some(row) = rows
            .iter()
            .find(|row| row.coord == Some((center.0 + 2, center.1 + 2)))
            .or_else(|| rows.iter().find(|row| row.coord.is_some()))
            && let Some(node) = h.ui()[tree].find(&row.key)
            && let Some(point) = fb2_tree_node_point(&mut h, tree, node)
        {
            h.click(point);
            let _ = h.render();
        }
        save_app_screenshot(&mut h, &format!("r7-map-entity-list-click-{label}.png"));
    }
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_entity_list_step_under_8ms() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("perf-entity-list") else {
        eprintln!("skipping perf_map_entity_list_step_under_8ms: test data missing");
        return;
    };
    let _ = base_map;
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let largest = project
        .map_documents
        .iter()
        .max_by_key(|(_, map)| {
            let w = map_model::map_width(map, &schema) + 1;
            let h = map_model::map_height(map, &schema) + 1;
            (w.saturating_mul(h), w.max(h))
        })
        .map(|(key, _)| key.clone())
        .expect("a map");
    let doc = m47_v1_open_map(&mut h, &largest);
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open").project.clone();
    let map = project.map_documents.get(&largest).expect("map").clone();
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .clone();
    let npc_key = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .next()
        .cloned()
        .expect("an NPC");
    let npc_name = crate::display::record_name(&project, "npcs", &npc_key);
    let width = map_model::map_width(&map, &schema);
    let height = map_model::map_height(&map, &schema);
    let mut records = Vec::new();
    for index in 0..60 {
        let x = 2 + (index % 10);
        let y = 2 + (index / 10);
        if x > width || y > height {
            break;
        }
        let mut record = map_model::entity_record(&schema, &npc_layer.key, &[]);
        map_model::set_entity_coord(&npc_layer, &mut record, x, y);
        crate::map_edit::set_record_value_path(
            &mut record,
            &npc_layer.fields,
            "npc",
            Value::Ref(RefValue::Key(npc_key.clone())),
        );
        crate::map_edit::set_record_value_path(
            &mut record,
            &npc_layer.fields,
            "amount",
            Value::Int(i64::from(index + 1)),
        );
        records.push(record);
    }
    assert!(
        records.len() >= 20,
        "the largest map has room for the test entities"
    );
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command: Command::SetMapEntityTiles {
            key: largest.clone(),
            layer: npc_layer.key.clone(),
            old: map
                .entity_layers
                .get(&npc_layer.key)
                .cloned()
                .unwrap_or_default(),
            new: records,
        },
        coalesce: false,
    }));
    let _ = h.render();
    let _ = h.render();
    h.send(Msg::Map(MapMsg::EntityFilter {
        doc: doc.clone(),
        text: npc_name,
    }));
    let _ = h.render();
    let (tree, panel) = {
        let dock = h.app().entity_list_dock.as_ref().expect("Entity List dock");
        (dock.tree, dock.panel)
    };
    h.ui().activate_panel(panel);
    let _ = h.render();
    let project = h.app().open.as_ref().expect("open").project.clone();
    let map = project.map_documents.get(&largest).expect("map").clone();
    let rows = crate::map_edit::entity_list::collect_entities(&project, &largest, &map, &schema);
    let npc_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.layer_key == npc_layer.key && row.coord.is_some())
        .collect();
    let first = npc_rows.first().expect("first NPC row");
    let second = npc_rows.get(1).expect("second NPC row");
    let node = h.ui()[tree].find(&first.key).expect("first node");
    h.ui()[tree].select(Some(node));
    h.focus_widget(tree);
    let _ = h.render();
    assert!(h.ui().focused() == Some(tree.id()));
    let mut msg_ms = Vec::new();
    let mut render_ms = Vec::new();
    for step in 0..20 {
        let key = if step % 2 == 0 {
            BevelKey::Down
        } else {
            BevelKey::Up
        };
        let started = Instant::now();
        h.press_key(key, Modifiers::NONE);
        msg_ms.push(started.elapsed().as_secs_f64() * 1000.0);
        let started = Instant::now();
        let _ = h.render();
        render_ms.push(started.elapsed().as_secs_f64() * 1000.0);
        let expected = if step % 2 == 0 { second } else { first };
        assert_eq!(
            h.app()
                .entity_list_dock
                .as_ref()
                .expect("dock")
                .selected_key
                .as_deref(),
            Some(expected.key.as_str()),
            "step {step} selects the next entity"
        );
        let state = map_doc_at(&h, &doc);
        let stamp = state
            .edit
            .stamp(&npc_layer.key)
            .expect("each step loads the brush stamp");
        let expected_amount = map.entity_layers[&npc_layer.key][expected.first_index]
            .get("amount")
            .and_then(map_model::value_i32);
        assert_eq!(
            stamp.records[0]
                .get("amount")
                .and_then(map_model::value_i32),
            expected_amount,
            "step {step} loads the selected entity's values"
        );
    }
    let avg = |values: &[f64]| values.iter().sum::<f64>() / values.len().max(1) as f64;
    let median = |values: &[f64]| {
        let mut sorted = values.to_vec();
        sorted.sort_by(f64::total_cmp);
        sorted.get(sorted.len() / 2).copied().unwrap_or(0.0)
    };
    let msg_median = median(&msg_ms);
    let total_median = median(
        &msg_ms
            .iter()
            .zip(render_ms.iter())
            .map(|(a, b)| a + b)
            .collect::<Vec<_>>(),
    );
    eprintln!(
        "perf map entity list step on largest map {largest}: msg avg {:.3} / median {:.3} / max {:.3} ms, render avg {:.3} / median {:.3} / max {:.3} ms, total median {:.3} ms",
        avg(&msg_ms),
        msg_median,
        msg_ms.iter().copied().fold(0.0f64, f64::max),
        avg(&render_ms),
        median(&render_ms),
        render_ms.iter().copied().fold(0.0f64, f64::max),
        total_median
    );
    perf_budget("map entity list step (message)", msg_median, 8.0, true);
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_map_warp_hover_under_8ms_on_halls_and_castle() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("perf-warp-hover") else {
        eprintln!("skipping perf_map_warp_hover_under_8ms_on_halls_and_castle: test data missing");
        return;
    };
    let _ = base_map;
    let form = h.app().form;
    h.ui().set_form_size(form, 1920, 1080);
    let _ = h.render();
    for (map_id, fallback_key) in [(47u32, "castle_maze"), (136u32, "hall_of_pain")] {
        let project = h.app().open.as_ref().expect("open").project.clone();
        let key = project
            .lock
            .table("maps")
            .and_then(|table| table.key_of(map_id))
            .cloned()
            .or_else(|| Key::new(fallback_key).ok())
            .filter(|key| project.map_documents.contains_key(key));
        let Some(key) = key else {
            eprintln!("skipping perf map {map_id}: map not in project");
            continue;
        };
        let doc = m47_v1_open_map(&mut h, &key);
        let _ = h.render();
        let map = project_map(&h, &key);
        let schema = project.map_schema().expect("schema");
        let warp_layer = entity_layer_by_role(schema, "warp").expect("warp layer");
        let warp_tiles: Vec<(i32, i32)> = entity_layer_records(&map, &warp_layer.key)
            .iter()
            .filter_map(|record| entity_coord(&warp_layer.fields, record))
            .collect();
        let first = warp_tiles.first().copied().unwrap_or((0, 0));
        center_tile(&mut h, &doc, first);
        let (rect, points) = {
            let map_doc = map_doc_at(&h, &doc);
            let rect = h.widget_rect(map_doc.viewport).expect("viewport");
            let mut points: Vec<Point> = warp_tiles
                .iter()
                .filter_map(|&tile| {
                    let (sx, sy) = map_doc.tile_screen_point(tile);
                    let point = Point::new(rect.x + sx, rect.y + sy);
                    (point.x > rect.x + 8
                        && point.x < rect.right() - 8
                        && point.y > rect.y + 8
                        && point.y < rect.bottom() - 8)
                        .then_some(point)
                })
                .take(24)
                .collect();
            if points.len() < 8 {
                let (cx, cy) = map_doc.tile_screen_point(first);
                for step in 0..16 {
                    let point = Point::new(
                        rect.x + cx + (step % 4) * 12 - 18,
                        rect.y + cy + (step / 4) * 10 - 15,
                    );
                    if point.x > rect.x + 4
                        && point.x < rect.right() - 4
                        && point.y > rect.y + 4
                        && point.y < rect.bottom() - 4
                        && !points.contains(&point)
                    {
                        points.push(point);
                    }
                }
            }
            (rect, points)
        };
        let _ = rect;
        assert!(!points.is_empty(), "the view has hover points");
        let mut ms = Vec::new();
        for step in 0..40 {
            let point = points[step % points.len()];
            let started = Instant::now();
            h.pointer_move(point);
            ms.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let mut sorted = ms.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        let max = sorted.last().copied().unwrap_or(0.0);
        eprintln!(
            "perf map {map_id} ({key}) warp hover ({} warps): median {median:.3} / max {max:.3} ms",
            warp_tiles.len()
        );
        perf_budget(&format!("map warp hover {map_id}"), median, 8.0, true);
    }
}

#[test]
#[ignore = "writes the r7-warps review screenshots to target/review"]
fn r7_warps_review_screenshots() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r7-warps-review", 1920, 1080)
    else {
        eprintln!("skipping r7 warps review screenshots: test data missing");
        return;
    };
    let schema = project.map_schema().expect("maps schema").clone();
    let key_for = |h: &Harness<App>, id: u32| -> Key {
        h.app()
            .open
            .as_ref()
            .expect("open")
            .project
            .lock
            .table("maps")
            .and_then(|table| table.key_of(id))
            .cloned()
            .unwrap_or_else(|| panic!("map id {id} in lock"))
    };
    let point_for = |h: &Harness<App>, doc: &DocKey, tile: (i32, i32)| -> Point {
        let map = map_doc_at(h, doc);
        let rect = h.widget_rect(map.viewport).expect("viewport");
        let (sx, sy) = map.tile_screen_point(tile);
        Point::new(rect.x + sx, rect.y + sy)
    };
    // Rest maps: same places as the pointing pictures, with the last two on
    // their dense warp halls.
    for (id, label, center) in [
        (136u32, "136", (13, 105)),
        (47u32, "47", (101, 55)),
        (5u32, "5", (31, 17)),
        (230u32, "230", (14, 5)),
        (130u32, "130", (17, 16)),
        (31u32, "31", (13, 7)),
    ] {
        let key = key_for(&h, id);
        let doc = m47_v1_open_map(&mut h, &key);
        let _ = center_tile(&mut h, &doc, center);
        h.pointer_move(Point::new(20, 20));
        let _ = h.render();
        save_app_screenshot(&mut h, &format!("r7-warps-{label}-rest.png"));
    }

    // Map 136: pointing at a warp and at its landing tile, with a large group.
    let key136 = key_for(&h, 136);
    let doc136 = m47_v1_open_map(&mut h, &key136);
    let map136 = h.app().open.as_ref().expect("open").project.map_documents[&key136].clone();
    let groups136 = crate::map_edit::warps::map_warp_groups(
        &h.app().open.as_ref().expect("open").project,
        &schema,
        &key136,
        &map136,
    );
    let group136 = groups136
        .groups()
        .iter()
        .filter(|group| group.local)
        .max_by_key(|group| group.warps.len())
        .expect("a local warp group on Hall of Pain")
        .clone();
    let warp_tile = groups136
        .records()
        .iter()
        .find(|record| {
            record.source_tile.is_some()
                && groups136.group_of(
                    groups136
                        .records()
                        .iter()
                        .position(|r| std::ptr::eq(r, *record))
                        .unwrap_or(0),
                ) == Some(group136.id)
        })
        .and_then(|record| record.source_tile)
        .expect("warp source tile");
    let landing_tile = group136.landing_tiles[0];
    let _ = center_tile(&mut h, &doc136, warp_tile);
    let point = point_for(&h, &doc136, warp_tile);
    h.pointer_move(point);
    let _ = h.render();
    save_app_screenshot(&mut h, "r7-warps-136-point-warp.png");
    // Frame the landing tile together with several of its 36 warps at 50 %.
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc136.clone(),
        zoom: 50,
    }));
    let _ = h.render();
    let _ = center_tile(&mut h, &doc136, (14, 121));
    {
        let map = map_doc_at(&h, &doc136);
        assert!(
            crate::map_doc::tile_in_view(map, landing_tile),
            "the landing tile is visible in its review picture"
        );
        let visible_warps = group136
            .source_tiles
            .iter()
            .filter(|&&tile| crate::map_doc::tile_in_view(map, tile))
            .count();
        assert!(
            visible_warps >= 20,
            "several warps of the landing group are visible: {visible_warps}"
        );
    }
    let point = point_for(&h, &doc136, landing_tile);
    h.pointer_move(point);
    let _ = h.render();
    save_app_screenshot(&mut h, "r7-warps-136-point-landing.png");
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc136.clone(),
        zoom: 100,
    }));
    let _ = h.render();

    // Map 136 with a destination in the brush while painting.
    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    send_layer(&mut h, &doc136, LayerId::Entity(warp_layer.key.clone()));
    send_tool(&mut h, &doc136, Tool::Brush);
    send_edit(
        &mut h,
        &doc136,
        MapEditMsg::StampCoordSet {
            layer: warp_layer.key.clone(),
            map_path: "to.map".into(),
            x_path: "to.x".into(),
            y_path: "to.y".into(),
            map: RefValue::Key(key136.clone()),
            x: landing_tile.0,
            y: landing_tile.1,
        },
    );
    let _ = center_tile(&mut h, &doc136, warp_tile);
    let paint_point = point_for(&h, &doc136, (warp_tile.0 - 1, warp_tile.1 - 1));
    h.pointer_move(paint_point);
    let _ = h.render();
    save_app_screenshot(&mut h, "r7-warps-136-paint.png");

    // Map 47: pointing at a warp whose large group lands off screen.
    let key47 = key_for(&h, 47);
    let doc47 = m47_v1_open_map(&mut h, &key47);
    let map47 = h.app().open.as_ref().expect("open").project.map_documents[&key47].clone();
    let groups47 = crate::map_edit::warps::map_warp_groups(
        &h.app().open.as_ref().expect("open").project,
        &schema,
        &key47,
        &map47,
    );
    let group47 = groups47
        .groups()
        .iter()
        .max_by_key(|group| group.warps.len())
        .expect("a warp group on Castle maze")
        .clone();
    let warp47 = group47.source_tiles[0];
    let _ = center_tile(&mut h, &doc47, warp47);
    let point = point_for(&h, &doc47, warp47);
    h.pointer_move(point);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(320));
    let _ = h.render();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !map_doc_at(&h, &doc47).warp_picture_image_ready() {
        assert!(Instant::now() < deadline, "picture render timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "r7-warps-47-point-picture.png");

    // Map 5: the store door at (36, 16).
    let key5 = key_for(&h, 5);
    let doc5 = m47_v1_open_map(&mut h, &key5);
    let _ = center_tile(&mut h, &doc5, (31, 17));
    let door = point_for(&h, &doc5, (36, 16));
    h.pointer_move(door);
    let _ = h.render();
    h.run_timers_after(Duration::from_millis(320));
    let _ = h.render();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !map_doc_at(&h, &doc5).warp_picture_image_ready() {
        assert!(Instant::now() < deadline, "store picture render timed out");
        let _ = h.wait_for_message(Duration::from_millis(50));
        let _ = h.render();
    }
    let _ = h.render();
    save_app_screenshot(&mut h, "r7-warps-5-point-store.png");

    // Map 230: the doorway at (14, 5).
    let key230 = key_for(&h, 230);
    let doc230 = m47_v1_open_map(&mut h, &key230);
    let _ = center_tile(&mut h, &doc230, (14, 5));
    let doorway = point_for(&h, &doc230, (14, 5));
    h.pointer_move(doorway);
    let _ = h.render();
    save_app_screenshot(&mut h, "r7-warps-230-point-doorway.png");
}

#[test]
fn palette_usage_counts_follow_paint_strokes_undo_and_redo() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("r12-palette-uses") else {
        eprintln!("skipping palette usage test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema");
    let ground = schema.map.as_ref().expect("map schema").graphic_layers[0]
        .key
        .clone();
    send_layer(&mut h, &doc, LayerId::Graphic(ground.clone()));
    let graphics =
        palette::graphic_palette_graphics(&project, schema.graphic_layer(&ground).expect("ground"));
    let uses = |h: &Harness<App>, value: i32| {
        let palette = h.app().palette_dock.as_ref().expect("palette");
        (
            palette.uses.get(&value).copied().unwrap_or(0),
            palette.tile_uses(value),
        )
    };
    let value = graphics
        .iter()
        .copied()
        .find(|value| uses(&h, *value) == (0, 0))
        .expect("an unused palette tile");
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: ground.clone(),
            graphic: value,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ResetShape);
    send_tool(&mut h, &doc, Tool::Brush);
    let start = uses(&h, value).0;
    let info = h
        .app()
        .palette_dock
        .as_ref()
        .expect("palette")
        .selection_info
        .expect("selection info");
    let info_rect = h.widget_rect(info).expect("selection info visible");
    let info_pixels = |h: &mut Harness<App>| {
        let image = h.render();
        let mut pixels = Vec::new();
        for y in info_rect.y.max(0)..info_rect.bottom().min(image.height as i32) {
            for x in info_rect.x.max(0)..info_rect.right().min(image.width as i32) {
                let at = ((y as u32 * image.width + x as u32) * 4) as usize;
                pixels.extend_from_slice(&image.pixels[at..at + 4]);
            }
        }
        pixels
    };
    let before_pixels = info_pixels(&mut h);
    click_tile(&mut h, &doc, (6, 6));
    let painted = uses(&h, value);
    assert_eq!(
        painted,
        (start + 1, start + 1),
        "painting one tile updates the palette and its drawn grid state"
    );
    let painted_pixels = info_pixels(&mut h);
    assert_ne!(
        before_pixels, painted_pixels,
        "the palette selection strip redraws to show the new use count"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    let undone = uses(&h, value);
    assert_eq!(
        undone,
        (start, start),
        "undo removes the painted tile from the palette and grid count"
    );
    assert_eq!(
        info_pixels(&mut h),
        before_pixels,
        "the selection strip redraws back to 'not used' after undo"
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    let _ = h.render();
    let redone = uses(&h, value);
    assert_eq!(
        redone,
        (start + 1, start + 1),
        "redo restores the painted tile count in the palette grid"
    );
    assert_eq!(
        info_pixels(&mut h),
        painted_pixels,
        "the selection strip redraws the count again after redo"
    );

    // A multi-tile drag with the 2x2 brush also updates the count as one stroke.
    h.send(Msg::View(crate::msg::ViewMsg::SetBrushShapePreset(2)));
    let _ = h.render();
    let a = center_tile(&mut h, &doc, (8, 8)).0;
    let b = center_tile(&mut h, &doc, (10, 8)).0;
    h.pointer_move(a);
    h.pointer_down();
    h.pointer_move(Point::new((a.x + b.x) / 2, a.y));
    h.pointer_move(b);
    h.pointer_up();
    let _ = h.render();
    let dragged = uses(&h, value);
    assert!(
        dragged.0 > redone.0 && dragged.1 == dragged.0,
        "a 2x2 drag counts the cells it painted in the palette and its grid: {dragged:?} vs {redone:?}"
    );
}
