//! M7 B2: cursor previews (D35), tile context menu (D27/D34) and stacked
//! spawn editing/copying (D31).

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

fn layer_graphic(
    project: &Project,
    source: &dyn BitmapSource,
    layer: &eostudio_core::schema::GraphicLayerDef,
) -> i32 {
    let gfx = layer
        .gfx
        .strip_prefix("gfx")
        .and_then(|digits| digits.parse::<u16>().ok())
        .expect("layer gfx library");
    palette::graphic_palette_graphics(project, layer)
        .into_iter()
        .find(|graphic| {
            let resource = i64::from(*graphic) + i64::from(layer.resource_offset);
            let reference = BitmapRef::new(gfx, u32::try_from(resource).unwrap_or(0));
            source.size(reference).is_some()
        })
        .unwrap_or(1)
}

fn find_graphic_key(project: &Project, table: &str, gfx_file: &str, max: i64) -> Option<Key> {
    let schema = project.schema(table)?;
    let field = schema.fields.iter().find(|field| {
        field
            .roles
            .iter()
            .any(|role| matches!(role, Role::Graphic(Some(file)) if file == gfx_file))
    })?;
    let records = project.tables.get(table)?;
    for (key, record) in records {
        if let Some(Value::Int(graphic)) = record.get(&field.name)
            && *graphic > 0
            && *graphic <= max
        {
            return Some(key.clone());
        }
    }
    None
}

fn scene_image(
    project: &Project,
    map: &map_model::MapDocument,
    source: &dyn BitmapSource,
    options: &eostudio_render::MapRenderOptions,
) -> eostudio_render::Rgba8 {
    let clock = Clock::from_ticks(0);
    let (scene, camera) = map_doc::build_scene_for_map(
        map,
        project,
        source,
        options,
        &clock,
        false,
        true,
        true,
        None,
        (420, 320),
        100,
    );
    eostudio_render::rasterise(&scene, source, 420, 320, camera)
}

fn assert_same_pixels(left: &eostudio_render::Rgba8, right: &eostudio_render::Rgba8, what: &str) {
    assert_eq!(
        (left.width, left.height),
        (right.width, right.height),
        "{what}"
    );
    if left.pixels != right.pixels {
        for y in 0..left.height {
            for x in 0..left.width {
                let at = ((y * left.width + x) * 4) as usize;
                let a = &left.pixels[at..at + 4];
                let b = &right.pixels[at..at + 4];
                if a != b {
                    panic!(
                        "{what}: first differing pixel at ({x}, {y}): preview {a:?} vs placed {b:?}"
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn preview_options(
    project: &Project,
    map: &map_model::MapDocument,
    schema: &Schema,
    doc: &crate::map_doc::MapDocument,
    tile: (i32, i32),
    alpha: u8,
    overlays: bool,
    specs: bool,
) -> eostudio_render::MapRenderOptions {
    let preview = preview::build_preview_with_alpha(
        project,
        map,
        schema,
        &doc.edit,
        Some(tile),
        doc.show_npcs,
        doc.show_items,
        alpha,
    );
    eostudio_render::MapRenderOptions::default()
        .with_center(tile.0, tile.1)
        .with_editor_overlays(overlays)
        .with_specs(specs)
        .with_animation(false)
        .with_preview(preview)
}

fn placed_options(
    tile: (i32, i32),
    overlays: bool,
    specs: bool,
) -> eostudio_render::MapRenderOptions {
    eostudio_render::MapRenderOptions::default()
        .with_center(tile.0, tile.1)
        .with_editor_overlays(overlays)
        .with_specs(specs)
        .with_animation(false)
}

#[test]
fn m7_b2_cursor_preview_matches_placed_render_pixel_for_pixel() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-b2-preview-pixels") else {
        eprintln!("skipping M7 B2 preview pixel test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let small_key = create_small_map(&mut h, &base_doc, 16, 16);
    let doc = DocKey::Map(small_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let source = h.app().bitmaps.as_ref().expect("bitmap source").clone();
    let other_map = project
        .map_documents
        .keys()
        .find(|key| **key != small_key)
        .cloned()
        .expect("another map for the warp destination");
    let map_schema = schema.map.as_ref().expect("map schema").clone();
    let mut sample = 0usize;
    let next_tile = |sample: &mut usize| {
        let tile = (2 + (*sample % 5) as i32 * 2, 2 + (*sample / 5) as i32 * 2);
        *sample += 1;
        tile
    };

    // Every graphic layer, including wall/roof anchoring and offsets.
    for layer in &map_schema.graphic_layers {
        let tile = next_tile(&mut sample);
        let graphic = layer_graphic(&project, &source, layer);
        send_layer(&mut h, &doc, LayerId::Graphic(layer.key.clone()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectGraphicTile {
                layer: layer.key.clone(),
                graphic,
            },
        );
        send_tool(&mut h, &doc, Tool::Brush);
        let before = project_map(&h, &small_key);
        let options = preview_options(
            &project,
            &before,
            &schema,
            map_doc_at(&h, &doc),
            tile,
            255,
            false,
            false,
        );
        let preview_image = scene_image(&project, &before, &source, &options);
        click_tile(&mut h, &doc, tile);
        let after = project_map(&h, &small_key);
        let placed = scene_image(
            &project,
            &after,
            &source,
            &placed_options(tile, false, false),
        );
        assert_same_pixels(
            &preview_image,
            &placed,
            &format!("graphic layer {}", layer.label),
        );
    }

    // Grid layer: the spec marker.
    let grid = map_schema.grid_layers[0].clone();
    {
        let tile = next_tile(&mut sample);
        send_layer(&mut h, &doc, LayerId::Grid(grid.key.clone()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectGridValue {
                layer: grid.key.clone(),
                value: 9,
            },
        );
        send_tool(&mut h, &doc, Tool::Brush);
        let before = project_map(&h, &small_key);
        let options = preview_options(
            &project,
            &before,
            &schema,
            map_doc_at(&h, &doc),
            tile,
            255,
            false,
            true,
        );
        let preview_image = scene_image(&project, &before, &source, &options);
        click_tile(&mut h, &doc, tile);
        let after = project_map(&h, &small_key);
        let placed = scene_image(
            &project,
            &after,
            &source,
            &placed_options(tile, false, true),
        );
        assert_same_pixels(&preview_image, &placed, "grid spec marker");
    }

    // Warp and Sign entity layers: editor markers.
    for role in ["warp", "sign"] {
        let layer = entity_layer_by_role(&schema, role)
            .expect("entity layer")
            .clone();
        let tile = next_tile(&mut sample);
        send_layer(&mut h, &doc, LayerId::Entity(layer.key.clone()));
        if role == "warp" {
            send_edit(
                &mut h,
                &doc,
                MapEditMsg::StampCoordSet {
                    layer: layer.key.clone(),
                    map_path: "to.map".into(),
                    x_path: "to.x".into(),
                    y_path: "to.y".into(),
                    map: RefValue::Key(other_map.clone()),
                    x: 3,
                    y: 3,
                },
            );
        }
        send_tool(&mut h, &doc, Tool::Brush);
        let before = project_map(&h, &small_key);
        let options = preview_options(
            &project,
            &before,
            &schema,
            map_doc_at(&h, &doc),
            tile,
            255,
            true,
            false,
        );
        let preview_image = scene_image(&project, &before, &source, &options);
        click_tile(&mut h, &doc, tile);
        let after = project_map(&h, &small_key);
        let placed = scene_image(
            &project,
            &after,
            &source,
            &placed_options(tile, true, false),
        );
        assert_same_pixels(&preview_image, &placed, &format!("entity layer {role}"));
    }

    // NPC Spawn: standing frame (including a two-record stack leafed around).
    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc layer")
        .clone();
    let npc_key = find_graphic_key(&project, "npcs", "gfx021", 240).expect("an NPC graphic");
    let npc_key2 = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .find(|key| *key != &npc_key)
        .cloned()
        .unwrap_or_else(|| npc_key.clone());
    {
        let tile = next_tile(&mut sample);
        send_layer(&mut h, &doc, LayerId::Entity(npc_layer.key.clone()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::StampRefSet {
                layer: npc_layer.key.clone(),
                path: "npc".to_owned(),
                value: RefValue::Key(npc_key.clone()),
            },
        );
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::AddStampRecord {
                layer: npc_layer.key.clone(),
            },
        );
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::SelectStamp {
                layer: npc_layer.key.clone(),
                index: 1,
            },
        );
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::StampRefSet {
                layer: npc_layer.key.clone(),
                path: "npc".to_owned(),
                value: RefValue::Key(npc_key2),
            },
        );
        send_tool(&mut h, &doc, Tool::Brush);
        let before = project_map(&h, &small_key);
        let options = preview_options(
            &project,
            &before,
            &schema,
            map_doc_at(&h, &doc),
            tile,
            255,
            false,
            false,
        );
        let preview_image = scene_image(&project, &before, &source, &options);
        click_tile(&mut h, &doc, tile);
        let after = project_map(&h, &small_key);
        let placed = scene_image(
            &project,
            &after,
            &source,
            &placed_options(tile, false, false),
        );
        assert_same_pixels(&preview_image, &placed, "NPC spawn stack");
        let records = map_model::entity_cell_records(
            &after,
            schema.entity_layer(&npc_layer.key).expect("layer"),
            tile.0,
            tile.1,
        );
        assert_eq!(records.len(), 2, "the whole NPC stack is painted");
    }

    // Item Spawn: item graphic.
    let item_layer = entity_layer_by_role(&schema, "item_spawn")
        .expect("item layer")
        .clone();
    let item_key =
        find_graphic_key(&project, "items", "gfx023", i64::MAX).expect("an item graphic");
    {
        let tile = next_tile(&mut sample);
        send_layer(&mut h, &doc, LayerId::Entity(item_layer.key.clone()));
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::StampRefSet {
                layer: item_layer.key.clone(),
                path: "item".to_owned(),
                value: RefValue::Key(item_key),
            },
        );
        send_edit(
            &mut h,
            &doc,
            MapEditMsg::StampInt {
                layer: item_layer.key.clone(),
                path: "amount".to_owned(),
                value: 3,
            },
        );
        send_tool(&mut h, &doc, Tool::Brush);
        let before = project_map(&h, &small_key);
        let options = preview_options(
            &project,
            &before,
            &schema,
            map_doc_at(&h, &doc),
            tile,
            255,
            false,
            false,
        );
        let preview_image = scene_image(&project, &before, &source, &options);
        click_tile(&mut h, &doc, tile);
        let after = project_map(&h, &small_key);
        let placed = scene_image(
            &project,
            &after,
            &source,
            &placed_options(tile, false, false),
        );
        assert_same_pixels(&preview_image, &placed, "item spawn");
    }

    // Eraser preview: the empty client cursor tile at every brush cell.
    let tile = next_tile(&mut sample);
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_tool(&mut h, &doc, Tool::Eraser);
    for dy in -1..=1 {
        for dx in -1..=1 {
            if (dx, dy) != (0, 0) {
                send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx, dy });
            }
        }
    }
    let map = project_map(&h, &small_key);
    let state = map_doc_at(&h, &doc);
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        &state.edit,
        Some(tile),
        state.show_npcs,
        state.show_items,
        160,
    )
    .expect("eraser preview");
    assert_eq!(preview.cursors.len(), 9, "3x3 eraser preview cells");
    assert!(preview.graphics.is_empty() && preview.entities.is_empty());
    for dy in -1..=1 {
        for dx in -1..=1 {
            assert!(preview.cursors.contains(&(tile.0 + dx, tile.1 + dy)));
        }
    }
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(tile.0, tile.1)
        .with_animation(false)
        .with_preview(Some(preview));
    let clock = Clock::from_ticks(0);
    let (scene, _) = map_doc::build_scene_for_map(
        &map,
        &project,
        &source,
        &options,
        &clock,
        false,
        true,
        true,
        None,
        (420, 320),
        100,
    );
    let cursors: Vec<_> = scene
        .sprites
        .iter()
        .filter(|sprite| {
            sprite.src == BitmapRef::new(2, 124)
                && sprite.src_rect == Some(eostudio_render::IRect::new(0, 0, 64, 32))
        })
        .collect();
    assert_eq!(cursors.len(), 9, "nine empty cursor tiles drawn");
}

#[test]
fn m7_b2_context_menu_copies_each_layer_and_follows_warp() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-b2-context-menu") else {
        eprintln!("skipping M7 B2 context menu test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let small_key = create_small_map(&mut h, &base_doc, 8, 8);
    let doc = DocKey::Map(small_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema").clone();
    let tile = (3, 3);

    let ground_graphic = 7;
    let object_graphic = layer_graphic(
        &project,
        h.app().bitmaps.as_ref().expect("source"),
        &map_schema.graphic_layers[1],
    );
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: ground_graphic,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, tile);

    send_layer(&mut h, &doc, LayerId::Graphic("objects".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "objects".to_owned(),
            graphic: object_graphic,
        },
    );
    click_tile(&mut h, &doc, tile);

    let grid = map_schema.grid_layers[0].clone();
    send_layer(&mut h, &doc, LayerId::Grid(grid.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGridValue {
            layer: grid.key.clone(),
            value: 9,
        },
    );
    click_tile(&mut h, &doc, tile);

    let warp_layer = entity_layer_by_role(&schema, "warp")
        .expect("warp layer")
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(warp_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: warp_layer.key.clone(),
            path: "to.map".to_owned(),
            value: RefValue::Key(base_map.clone()),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: warp_layer.key.clone(),
            path: "to.x".to_owned(),
            value: 4,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: warp_layer.key.clone(),
            path: "to.y".to_owned(),
            value: 5,
        },
    );
    click_tile(&mut h, &doc, tile);

    let npc_layer = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc layer")
        .clone();
    let npc_key = find_graphic_key(&project, "npcs", "gfx021", 240).expect("an NPC graphic");
    let npc_key2 = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .find(|key| *key != &npc_key)
        .cloned()
        .unwrap_or_else(|| npc_key.clone());
    send_layer(&mut h, &doc, LayerId::Entity(npc_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key.clone()),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::AddStampRecord {
            layer: npc_layer.key.clone(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectStamp {
            layer: npc_layer.key.clone(),
            index: 1,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: npc_layer.key.clone(),
            path: "npc".to_owned(),
            value: RefValue::Key(npc_key2.clone()),
        },
    );
    click_tile(&mut h, &doc, tile);

    let item_layer = entity_layer_by_role(&schema, "item_spawn")
        .expect("item layer")
        .clone();
    let item_key =
        find_graphic_key(&project, "items", "gfx023", i64::MAX).expect("an item graphic");
    send_layer(&mut h, &doc, LayerId::Entity(item_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampRefSet {
            layer: item_layer.key.clone(),
            path: "item".to_owned(),
            value: RefValue::Key(item_key.clone()),
        },
    );
    click_tile(&mut h, &doc, tile);

    let sign_layer = entity_layer_by_role(&schema, "sign")
        .expect("sign layer")
        .clone();
    send_layer(&mut h, &doc, LayerId::Entity(sign_layer.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampSignTitle {
            layer: sign_layer.key.clone(),
            text: "Welcome".to_owned(),
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampSignMessage {
            layer: sign_layer.key.clone(),
            text: " to town".to_owned(),
        },
    );
    click_tile(&mut h, &doc, tile);

    // Right-click without dragging opens the tile context menu.
    send_tool(&mut h, &doc, Tool::Brush);
    let (point, rect) = center_tile(&mut h, &doc, tile);
    assert!(point.x >= rect.x && point.x < rect.right());
    h.right_click(point);
    let _ = h.render();
    let items = h.menu_items();
    let captions: Vec<&str> = items.iter().map(|(caption, _)| caption.as_str()).collect();
    for expected in [
        "Brush",
        "Eraser",
        "Fill Bucket",
        "Eye Dropper",
        "Follow warp",
        "Copy Ground",
        "Copy Objects",
        "Copy Specs",
        "Copy Warps",
        "Copy NPC Spawns",
        "Copy Item Spawns",
        "Copy Signs",
    ] {
        assert!(
            captions.iter().any(|caption| caption == &expected),
            "context menu has {expected}: {captions:?}"
        );
    }
    assert!(
        items
            .iter()
            .any(|(caption, enabled)| caption == "Follow warp" && *enabled),
        "Follow warp is enabled for a valid destination"
    );
    save_app_screenshot(&mut h, "m7-b2-context-menu.png");

    // Switch tool entry.
    choose_menu_item(&mut h, "Eraser");
    assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Eraser);

    // Copy Ground loads the graphic and activates the layer.
    send_layer(&mut h, &doc, LayerId::Grid(grid.key.clone()));
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy Ground");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Graphic("ground".to_owned())
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("ground"),
        ground_graphic
    );

    // Copy Objects.
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy Objects");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Graphic("objects".to_owned())
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.graphic_selected("objects"),
        object_graphic
    );

    // Copy Specs loads the spec value.
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy Specs");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Grid(grid.key.clone())
    );
    assert_eq!(map_doc_at(&h, &doc).edit.grid_selected(&grid.key), 9);

    // Copy Warps loads the whole warp record into the stamp.
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy Warps");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Entity(warp_layer.key.clone())
    );
    let warp_stamp = map_doc_at(&h, &doc)
        .edit
        .stamp(&warp_layer.key)
        .expect("warp stamp")
        .records
        .clone();
    let map_now = project_map(&h, &small_key);
    let warp_records = map_model::entity_cell_records(
        &map_now,
        schema.entity_layer(&warp_layer.key).expect("warp layer"),
        tile.0,
        tile.1,
    );
    assert_eq!(
        warp_stamp, warp_records,
        "Copy loads the tile's warp record"
    );

    // Copy NPC Spawns loads the whole stack (D31).
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy NPC Spawns");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Entity(npc_layer.key.clone())
    );
    let npc_stamp = map_doc_at(&h, &doc)
        .edit
        .stamp(&npc_layer.key)
        .expect("npc stamp")
        .records
        .clone();
    let npc_records = map_model::entity_cell_records(
        &map_now,
        schema.entity_layer(&npc_layer.key).expect("npc layer"),
        tile.0,
        tile.1,
    );
    assert_eq!(npc_stamp.len(), 2, "Copy loads the whole spawn stack");
    assert_eq!(npc_stamp, npc_records);
    assert_eq!(
        npc_stamp[0].get("npc"),
        Some(&Value::Ref(RefValue::Key(npc_key)))
    );
    assert_eq!(
        npc_stamp[1].get("npc"),
        Some(&Value::Ref(RefValue::Key(npc_key2)))
    );

    // Editing the stamp's selected record and painting updates the whole stack.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectStamp {
            layer: npc_layer.key.clone(),
            index: 1,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::StampInt {
            layer: npc_layer.key.clone(),
            path: "amount".to_owned(),
            value: 5,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    click_tile(&mut h, &doc, tile);
    let edited = project_map(&h, &small_key);
    let edited_records = map_model::entity_cell_records(
        &edited,
        schema.entity_layer(&npc_layer.key).expect("npc layer"),
        tile.0,
        tile.1,
    );
    assert_eq!(edited_records.len(), 2, "the whole stack is rewritten");
    assert_eq!(edited_records[1].get("amount"), Some(&Value::Int(5)));

    // Copy Item Spawns and Signs.
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy Item Spawns");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Entity(item_layer.key.clone())
    );
    let item_stamp = map_doc_at(&h, &doc)
        .edit
        .stamp(&item_layer.key)
        .expect("item stamp")
        .records
        .clone();
    assert_eq!(
        item_stamp[0].get("item"),
        Some(&Value::Ref(RefValue::Key(item_key)))
    );

    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Copy Signs");
    assert_eq!(
        map_doc_at(&h, &doc).edit.active_layer,
        LayerId::Entity(sign_layer.key.clone())
    );
    let sign_stamp = map_doc_at(&h, &doc)
        .edit
        .stamp(&sign_layer.key)
        .expect("sign stamp")
        .records
        .clone();
    let sign_text = map_model::sign_text(&sign_stamp[0]);
    assert_eq!(sign_text.title, "Welcome");
    assert_eq!(sign_text.message, " to town");

    // Right-drag still pans and leaves no menu open.
    let small_doc_state = map_doc_at(&h, &DocKey::Map(small_key));
    let small_viewport = small_doc_state.viewport;
    let rect = h.widget_rect(small_viewport).expect("small map viewport");
    let drag_point = Point::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
    h.pointer_move(drag_point);
    h.mouse_button(MouseButton::Right, true);
    h.pointer_move(Point::new(drag_point.x + 30, drag_point.y + 8));
    h.mouse_button(MouseButton::Right, false);
    let _ = h.render();
    assert!(
        h.menu_items().is_empty(),
        "right-drag opens no context menu"
    );

    // Follow warp opens/centres the destination map.
    let (point, _) = center_tile(&mut h, &doc, tile);
    h.right_click(point);
    let _ = h.render();
    choose_menu_item(&mut h, "Follow warp");
    let base_state = map_doc_at(&h, &base_doc);
    assert_eq!(
        base_state.center,
        (4, 5),
        "Follow warp centers the destination map on the warp target"
    );
}

fn choose_menu_item(h: &mut Harness<App>, needle: &str) {
    let items = h.menu_items();
    let index = items
        .iter()
        .position(|(caption, enabled)| *enabled && caption.replace('&', "").contains(needle))
        .unwrap_or_else(|| panic!("menu item {needle} in {items:?}"));
    for _ in 0..=index {
        h.press_key(InputKey::Down, Modifiers::NONE);
    }
    h.press_key(InputKey::Enter, Modifiers::NONE);
    let _ = h.render();
}

#[test]
fn m7_b2_preview_and_context_menu_screenshots() {
    let Some((_temp, _hooks, mut h, map_key)) = open_fixture("m7-b2-shots") else {
        eprintln!("skipping M7 B2 screenshot test: test data missing");
        return;
    };
    let doc = DocKey::Map(map_key);
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    let map_schema = schema.map.as_ref().expect("map schema").clone();
    let source = h.app().bitmaps.as_ref().expect("source").clone();
    let wall = map_schema
        .graphic_layers
        .iter()
        .find(|layer| layer.key == "down_wall")
        .or_else(|| {
            map_schema
                .graphic_layers
                .iter()
                .find(|layer| layer.key == "right_wall")
        })
        .expect("a wall layer")
        .clone();
    let graphic = layer_graphic(&project, &source, &wall);
    send_layer(&mut h, &doc, LayerId::Graphic(wall.key.clone()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: wall.key.clone(),
            graphic,
        },
    );
    send_tool(&mut h, &doc, Tool::Brush);
    for dy in -1..=1 {
        for dx in -1..=1 {
            if (dx, dy) != (0, 0) {
                send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx, dy });
            }
        }
    }
    let center = map_doc_at(&h, &doc).center;
    let (point, rect) = center_tile(&mut h, &doc, center);
    assert!(point.x >= rect.x && point.x < rect.right());
    h.pointer_move(point);
    h.render();
    save_app_screenshot(&mut h, "m7-b2-brush-preview-wall.png");

    send_tool(&mut h, &doc, Tool::Eraser);
    h.pointer_move(Point::new(point.x + 1, point.y));
    h.render();
    save_app_screenshot(&mut h, "m7-b2-eraser-preview.png");
}

#[test]
fn fb5_maps_blank_ground_hover_preview_draws_background_tile_and_cursor() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("fb5-maps-blank-preview") else {
        eprintln!("skipping blank ground preview test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map);
    let small_key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(small_key.clone());
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("maps schema").clone();
    // Set a distinctive fill tile so an accidental fill-tile preview would show.
    let fill = 11i32;
    let old_fill = project_map(&h, &small_key)
        .header
        .get("fill_tile")
        .cloned()
        .unwrap_or(Value::Int(0));
    h.send(Msg::Command(CommandMsg::Apply {
        doc: base_doc.clone(),
        command: Command::SetMapHeader {
            map: small_key.clone(),
            path: FieldPath::new("fill_tile"),
            old: old_fill,
            new: Value::Int(i64::from(fill)),
        },
        coalesce: false,
    }));
    h.render();
    send_layer(&mut h, &doc, LayerId::Graphic("ground".to_owned()));
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: "ground".to_owned(),
            graphic: 0,
        },
    );
    // 3x3 brush shape: every brush cell gets a background-coloured tile.
    for dy in -1..=1 {
        for dx in -1..=1 {
            if (dx, dy) != (0, 0) {
                send_edit(&mut h, &doc, MapEditMsg::ToggleShapeCell { dx, dy });
            }
        }
    }
    let tile = (3, 3);
    let (point, _) = center_tile(&mut h, &doc, tile);
    h.pointer_move(point);
    let _ = h.render();
    save_app_screenshot(&mut h, "fb5-maps-blank-ground-hover.png");
    let map = project_map(&h, &small_key);
    let state = map_doc_at(&h, &doc);
    let preview = preview::build_preview_with_alpha(
        &project,
        &map,
        &schema,
        &state.edit,
        Some(tile),
        state.show_npcs,
        state.show_items,
        160,
    )
    .expect("blank ground preview");
    assert_eq!(
        preview.graphics.len(),
        9,
        "one preview graphic per brush cell"
    );
    assert!(
        preview
            .graphics
            .iter()
            .all(|cell| cell.graphic == 0 && cell.layer == 0),
        "blank ground previews graphic 0 on every brush cell"
    );
    let source = h.app().bitmaps.as_ref().expect("source").clone();
    let options = eostudio_render::MapRenderOptions::default()
        .with_center(tile.0, tile.1)
        .with_animation(false)
        .with_cursor(Some(tile))
        .with_preview(Some(preview));
    let clock = Clock::from_ticks(0);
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
        (420, 320),
        100,
    );
    let blank_tiles = scene
        .sprites
        .iter()
        .filter(|sprite| sprite.src == eostudio_render::map::blank_preview_ref())
        .count();
    assert_eq!(
        blank_tiles, 9,
        "a background-colored tile is drawn over every brush cell"
    );
    let cursors = scene
        .sprites
        .iter()
        .filter(|sprite| {
            sprite.src == BitmapRef::new(2, 124)
                && sprite.src_rect == Some(eostudio_render::IRect::new(0, 0, 64, 32))
        })
        .count();
    assert_eq!(cursors, 1, "the usual EO tile cursor is still drawn");
    let image = eostudio_render::rasterise(&scene, &source, 420, 320, camera);
    let pixel = image.pixel(210, 160).expect("center pixel");
    assert_eq!(
        pixel[..3],
        eostudio_render::CLIENT_CLEAR,
        "the hovered blank ground cell shows the background color"
    );
}
