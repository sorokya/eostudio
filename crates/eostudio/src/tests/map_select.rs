use super::harness::*;
use crate::map_edit::{
    MapEditMsg, clipboard,
    layers::LayerId,
    select::{self, Selection},
    tools::Tool,
};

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

fn send_command(h: &mut Harness<App>, doc: &DocKey, command: Command) {
    h.send(Msg::Command(CommandMsg::Apply {
        doc: doc.clone(),
        command,
        coalesce: false,
    }));
    let _ = h.render();
}

fn create_small_map(h: &mut Harness<App>, open_doc: &DocKey, width: i32, height: i32) -> Key {
    let project = h.app().open.as_ref().expect("project open").project.clone();
    let command = edit::create_map_command(&project, width, height).expect("create map command");
    let Command::CreateMap { key, .. } = &command else {
        panic!("create_map_command returns CreateMap");
    };
    let key = key.clone();
    send_command(h, open_doc, command);
    m47_v1_open_map(h, &key);
    h.render();
    key
}

fn viewport_of(
    h: &Harness<App>,
    doc: &DocKey,
) -> bevel::Handle<bevel::Viewport<Msg, eostudio_render::gpu::SceneViewport>> {
    map_doc_at(h, doc).viewport
}

fn activate_doc(h: &mut Harness<App>, doc: &DocKey) {
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    let _ = h.render();
    let _ = h.render();
}

fn center_on(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    let _ = h.render();
}

fn tile_point(h: &Harness<App>, doc: &DocKey, tile: (i32, i32)) -> (Point, bevel::Rect) {
    let map = map_doc_at(h, doc);
    let rect = h.widget_rect(map.viewport).expect("map viewport");
    let (sx, sy) = map.tile_screen_point(tile);
    let point = Point::new(rect.x + sx, rect.y + sy);
    assert!(
        point.x >= rect.x && point.x < rect.right() && point.y >= rect.y && point.y < rect.bottom(),
        "tile {tile:?} visible at {point:?} in {rect:?}"
    );
    (point, rect)
}

fn drag_tiles(h: &mut Harness<App>, doc: &DocKey, from: (i32, i32), to: (i32, i32)) {
    let mid = ((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    center_on(h, doc, mid);
    let (p1, _) = tile_point(h, doc, from);
    let (p2, _) = tile_point(h, doc, to);
    h.pointer_move(p1);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(p2);
    h.mouse_button(MouseButton::Left, false);
    h.render();
}

fn focus_view(h: &mut Harness<App>, doc: &DocKey) {
    let viewport = viewport_of(h, doc);
    h.focus_widget(viewport);
    h.render();
}

/// Double-clicks a map tile through the harness (which scripts the click count, so
/// the test does not depend on wall-clock timing under load).
fn double_click_tile(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    let (position, rect) = {
        let map = map_doc_at(h, doc);
        let (sx, sy) = map.tile_screen_point(tile);
        let viewport = map.viewport;
        let rect = h.widget_rect(viewport).expect("map viewport visible");
        (Point::new(rect.x + sx, rect.y + sy), rect)
    };
    assert!(
        position.x >= rect.x
            && position.x < rect.right()
            && position.y >= rect.y
            && position.y < rect.bottom(),
        "tile {tile:?} is visible in the map viewport"
    );
    h.double_click(position);
    h.render();
}

fn setup_map_content(
    h: &mut Harness<App>,
    doc: &DocKey,
    map_key: &Key,
    width: i32,
    height: i32,
) -> (String, String, String, Value, Value) {
    let project = h.app().open.as_ref().expect("open").project.clone();
    let schema = project.map_schema().expect("schema").clone();
    let ground_key = schema.map.as_ref().expect("map schema").graphic_layers[0]
        .key
        .clone();
    let grid_def = schema.map.as_ref().expect("map schema").grid_layers[0].clone();
    let grid_key = grid_def.key.clone();
    let grid_value = schema
        .enum_def(&grid_def.enum_name)
        .and_then(|def| def.variant(9))
        .map(|variant| Value::Enum(variant.to_owned()))
        .unwrap_or(Value::Int(9));
    let npc_def = entity_layer_by_role(&schema, "npc_spawn")
        .expect("npc spawn layer")
        .clone();
    let npc_layer = npc_def.key.clone();
    let npc_key = project
        .tables
        .get("npcs")
        .expect("npcs")
        .keys()
        .next()
        .cloned()
        .expect("an NPC");

    let mut commands = Vec::new();
    for (x, y, graphic) in [(1, 1, 5), (2, 1, 6), (1, 2, 7)] {
        commands.push(Command::SetMapGraphicTile {
            key: map_key.clone(),
            layer: ground_key.clone(),
            x,
            y,
            old: None,
            new: Some(graphic),
        });
    }
    commands.push(Command::SetMapGridTile {
        key: map_key.clone(),
        layer: grid_key.clone(),
        x: 1,
        y: 1,
        old: None,
        new: Some(grid_value.clone()),
    });
    let mut record = map_model::entity_record(
        &schema,
        &npc_layer,
        &[
            ("npc", Value::Ref(RefValue::Key(npc_key.clone()))),
            ("amount", Value::Int(2)),
        ],
    );
    map_model::set_entity_coord(&npc_def, &mut record, 1, 2);
    commands.push(Command::SetMapEntities {
        key: map_key.clone(),
        layer: npc_layer.clone(),
        x: 1,
        y: 2,
        old: Vec::new(),
        new: vec![(0, record)],
    });
    let _ = (width, height);
    send_command(h, doc, Command::Composite(commands));
    (
        ground_key,
        grid_key,
        npc_layer,
        grid_value,
        Value::Ref(RefValue::Key(npc_key)),
    )
}

#[test]
fn m7_d_selection_geometry_and_adjust_drag() {
    let a = Selection::from_corners((4, 2), (1, 5));
    assert_eq!((a.x0, a.y0, a.x1, a.y1), (1, 2, 4, 5));
    assert_eq!((a.width(), a.height()), (4, 4));
    assert!(a.contains((1, 2)) && a.contains((4, 5)));
    assert!(!a.contains((0, 2)) && !a.contains((4, 6)));
    let corners = a.iso_corners();
    // The iso parallelogram has four distinct corners with top above bottom.
    assert_eq!(corners[0].0, corners[2].0, "top and bottom share x");
    assert_eq!(corners[1].1, corners[3].1, "right and left share y");
    assert!(corners[0].1 < corners[1].1 && corners[1].1 < corners[2].1);
    assert_eq!(
        Selection::from_corners((3, 3), (3, 3)).clamp_to(5, 5),
        Some(Selection {
            x0: 3,
            y0: 3,
            x1: 3,
            y1: 3
        })
    );

    // New drag from one tile to another builds a normalized rectangle.
    let drag = select::drag_mode_for(None, (4, 1));
    assert_eq!(
        select::apply_drag(drag, (2, 3), 5, 5),
        Some(Selection::from_corners((4, 1), (2, 3)))
    );
    // A small handle drag resizes and keeps the opposite edge fixed.
    let resize = select::SelectionDrag {
        mode: select::DragMode::Resize {
            handle: select::Handle::TopLeft,
            original: a,
        },
        moved: true,
        start_point: (0, 0),
    };
    assert_eq!(
        select::apply_drag(resize, (0, 1), 5, 5),
        Some(Selection {
            x0: 0,
            y0: 1,
            x1: 4,
            y1: 5
        })
    );
    // Interior drag moves the rectangle (and its contents), clamped to the map.
    let mov = select::drag_mode_for(Some(a), (2, 3));
    assert_eq!(
        select::apply_drag(mov, (4, 5), 5, 5),
        Some(Selection {
            x0: 2,
            y0: 2,
            x1: 5,
            y1: 5
        })
    );
}

#[test]
fn m7_d_select_copy_cut_paste_entities_undo_and_clip() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-d-clipboard") else {
        eprintln!("skipping map selection clipboard test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key_a = create_small_map(&mut h, &base_doc, 6, 6);
    let doc_a = DocKey::Map(key_a.clone());
    let (ground_key, grid_key, npc_layer, grid_value, npc_ref) =
        setup_map_content(&mut h, &doc_a, &key_a, 6, 6);
    h.send(Msg::View(ViewMsg::ToggleMapSpecs));
    h.render();
    center_on(&mut h, &doc_a, (3, 3));
    send_tool(&mut h, &doc_a, Tool::Select);

    // Draw a 2×2 selection by dragging on the map.
    drag_tiles(&mut h, &doc_a, (1, 1), (2, 2));
    assert_eq!(
        map_doc_at(&h, &doc_a).edit.selection,
        Some(Selection {
            x0: 1,
            y0: 1,
            x1: 2,
            y1: 2
        })
    );
    // A corner drag only resizes from a small handle; a click selects one tile.
    assert_eq!(map_doc_at(&h, &doc_a).edit.selection.unwrap().width(), 2);
    send_edit(&mut h, &doc_a, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc_a, (1, 1), (2, 2));
    assert_eq!(map_doc_at(&h, &doc_a).edit.selection.unwrap().width(), 2);

    focus_view(&mut h, &doc_a);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    h.render();
    let copied = h
        .app()
        .clipboard
        .clone()
        .expect("clipboard has copied cells");
    assert_eq!((copied.width, copied.height), (2, 2));
    assert!(copied.layers.len() > 3, "all visible layers are copied");
    let ground_layer = copied
        .layers
        .iter()
        .find(|layer| matches!(layer, clipboard::ClipboardLayer::Graphic { key, .. } if key == &ground_key))
        .expect("ground layer copied");
    let clipboard::ClipboardLayer::Graphic { cells, .. } = ground_layer else {
        unreachable!()
    };
    assert_eq!(cells, &vec![Some(5), Some(6), Some(7), None]);
    let npc_layer_copy = copied
        .layers
        .iter()
        .find(|layer| matches!(layer, clipboard::ClipboardLayer::Entity { key, .. } if key == &npc_layer))
        .expect("npc layer copied");
    let clipboard::ClipboardLayer::Entity { cells, .. } = npc_layer_copy else {
        unreachable!()
    };
    // Entity at (1,2) is copied at row 1 column 0 with its fields and ref.
    let entity_cell = &cells[2];
    assert_eq!(entity_cell.len(), 1);
    assert_eq!(entity_cell[0].get("npc"), Some(&npc_ref));
    assert_eq!(entity_cell[0].get("amount"), Some(&Value::Int(2)));

    // Paste within the same map at the hovered tile, with a floating preview.
    let before_paste = project_map(&h, &key_a);
    let undo_before_paste = doc_index(&h, &doc_a);
    let undo_len_before = h.app().documents[undo_before_paste].undo.len();
    let (target, _) = tile_point(&h, &doc_a, (5, 4));
    h.pointer_move(target);
    let before_preview = h.render();
    focus_view(&mut h, &doc_a);
    h.press_key(BevelKey::Char('v'), command_modifiers());
    h.render();
    assert!(map_doc_at(&h, &doc_a).edit.paste_preview.is_some());
    h.pointer_move(target);
    let after_preview = h.render();
    assert_eq!(
        map_doc_at(&h, &doc_a)
            .edit
            .paste_preview
            .expect("preview")
            .tile,
        Some((5, 4))
    );
    // The pending paste draws its copied graphics, spec and NPC translucently
    // under the cursor, and the rendered pixels inside the paste area change.
    let viewport = map_doc_at(&h, &doc_a).viewport;
    let preview_sprites = h.ui()[viewport]
        .renderer()
        .scene()
        .sprites
        .iter()
        .filter(|sprite| sprite.blend == Blend::Alpha(160))
        .count();
    assert!(
        preview_sprites >= 5,
        "paste preview draws copied ground (3), spec (1) and NPC (1) sprites: {preview_sprites}"
    );
    let mut changed = 0usize;
    for dy in -5..=5 {
        for dx in -5..=5 {
            let x = (target.x + dx).max(0) as u32;
            let y = (target.y + dy).max(0) as u32;
            if before_preview.pixel(x, y) != after_preview.pixel(x, y) {
                changed += 1;
            }
        }
    }
    assert!(
        changed > 0,
        "paste preview changes pixels inside the target tile"
    );
    save_app_screenshot(&mut h, "fb4-maps-paste-preview.png");
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    h.render();
    assert!(
        map_doc_at(&h, &doc_a).edit.paste_preview.is_none(),
        "Esc cancels the floating paste preview"
    );
    // Start the paste again (Esc also cleared the selection, so re-select).
    assert!(map_doc_at(&h, &doc_a).edit.selection.is_none());
    drag_tiles(&mut h, &doc_a, (1, 1), (2, 2));
    assert!(map_doc_at(&h, &doc_a).edit.selection.is_some());
    focus_view(&mut h, &doc_a);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    h.press_key(BevelKey::Char('v'), command_modifiers());
    h.render();
    let (target, _) = tile_point(&h, &doc_a, (4, 4));
    h.pointer_move(target);
    h.render();
    h.click(target);
    h.render();
    assert!(map_doc_at(&h, &doc_a).edit.paste_preview.is_none());
    let after_paste = project_map(&h, &key_a);
    assert_eq!(
        map_model::graphic_cell(&after_paste, &ground_key, 4, 4),
        Some(5)
    );
    assert_eq!(
        map_model::graphic_cell(&after_paste, &ground_key, 5, 4),
        Some(6)
    );
    assert_eq!(
        map_model::graphic_cell(&after_paste, &ground_key, 4, 5),
        Some(7)
    );
    assert_eq!(
        map_model::grid_cell(&after_paste, &grid_key, 4, 4),
        Some(grid_value.clone())
    );
    let schema_snapshot = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_schema()
        .unwrap()
        .clone();
    let entity_def = entity_layer_by_role(&schema_snapshot, "npc_spawn")
        .unwrap()
        .clone();
    let records = map_model::entity_cell_records(&after_paste, &entity_def, 4, 5);
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].get("npc"), Some(&npc_ref));
    assert_eq!(records[0].get("amount"), Some(&Value::Int(2)));
    assert_eq!(entity_coord(&entity_def.fields, &records[0]), Some((4, 5)));
    assert_eq!(
        h.app().documents[undo_before_paste].undo.len(),
        undo_len_before + 1,
        "paste is one undo step"
    );

    // Undo and redo of paste are exact.
    h.send(Msg::Menu(MenuMsg::Undo));
    h.render();
    assert_eq!(project_map(&h, &key_a), before_paste, "undo paste exact");
    h.send(Msg::Menu(MenuMsg::Redo));
    h.render();
    assert_eq!(project_map(&h, &key_a), after_paste, "redo paste exact");

    // Cut is one undo step and clears every copied layer in the selection.
    let before_cut = project_map(&h, &key_a);
    // The pasted area is selected afterwards; reselect the original region.
    assert_eq!(
        map_doc_at(&h, &doc_a).edit.selection,
        Some(Selection {
            x0: 4,
            y0: 4,
            x1: 5,
            y1: 5
        }),
        "the pasted area is selected afterwards"
    );
    send_edit(&mut h, &doc_a, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc_a, (1, 1), (2, 2));
    assert!(map_doc_at(&h, &doc_a).edit.selection.is_some());
    focus_view(&mut h, &doc_a);
    let undo_len_before_cut = h.app().documents[undo_before_paste].undo.len();
    h.press_key(BevelKey::Char('x'), command_modifiers());
    h.render();
    let after_cut = project_map(&h, &key_a);
    assert_eq!(map_model::graphic_cell(&after_cut, &ground_key, 1, 1), None);
    assert_eq!(map_model::graphic_cell(&after_cut, &ground_key, 2, 1), None);
    assert_eq!(map_model::grid_cell(&after_cut, &grid_key, 1, 1), None);
    assert!(
        map_model::entity_cell_records(&after_cut, &entity_def, 1, 2).is_empty(),
        "cut clears entity records"
    );
    assert_eq!(
        h.app().documents[undo_before_paste].undo.len(),
        undo_len_before_cut + 1,
        "cut is one undo step"
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    h.render();
    assert_eq!(project_map(&h, &key_a), before_cut, "undo cut exact");
    h.send(Msg::Menu(MenuMsg::Redo));
    h.render();
    assert_eq!(project_map(&h, &key_a), after_cut, "redo cut exact");

    // Cross-map paste: the clipboard is app-owned and works in another map tab.
    let key_b = create_small_map(&mut h, &doc_a, 6, 6);
    let doc_b = DocKey::Map(key_b.clone());
    center_on(&mut h, &doc_b, (3, 3));
    focus_view(&mut h, &doc_b);
    h.press_key(BevelKey::Char('v'), command_modifiers());
    h.render();
    let (target_b, _) = tile_point(&h, &doc_b, (2, 2));
    h.pointer_move(target_b);
    h.render();
    h.click(target_b);
    h.render();
    let map_b = project_map(&h, &key_b);
    assert_eq!(map_model::graphic_cell(&map_b, &ground_key, 2, 2), Some(5));
    assert_eq!(map_model::graphic_cell(&map_b, &ground_key, 3, 2), Some(6));
    assert_eq!(map_model::graphic_cell(&map_b, &ground_key, 2, 3), Some(7));
    let records_b = map_model::entity_cell_records(&map_b, &entity_def, 2, 3);
    assert_eq!(records_b.len(), 1);
    assert_eq!(records_b[0].get("npc"), Some(&npc_ref));

    // Clipping at map bounds: pasting the 2×2 clipboard at (6,6) clips the
    // out-of-bounds cells and reports the count.
    let (paste_outcome, copied) = {
        let open = h.app().open.as_ref().expect("open");
        let clipboard = h.app().clipboard.clone().expect("clipboard");
        let outcome = clipboard::build_paste_command(&open.project, &key_b, &clipboard, (6, 6));
        (outcome, clipboard)
    };
    assert!(
        paste_outcome.clipped > 0,
        "cells outside the map are clipped"
    );
    assert!(paste_outcome.placed > 0, "in-bounds cells still paste");
    let _ = copied;
    // The UI paste reports the clipped count in the status bar.
    focus_view(&mut h, &doc_b);
    h.press_key(BevelKey::Char('v'), command_modifiers());
    h.render();
    let (edge_point, _) = tile_point(&h, &doc_b, (6, 6));
    h.pointer_move(edge_point);
    h.render();
    h.click(edge_point);
    h.render();
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("clipped at map bounds"),
        "paste reports clipped cells: {message}"
    );

    // Delete clears selected cells on the copied layers.
    activate_doc(&mut h, &doc_a);
    center_on(&mut h, &doc_a, (3, 3));
    drag_tiles(&mut h, &doc_a, (4, 4), (5, 4));
    focus_view(&mut h, &doc_a);
    h.press_key(BevelKey::Delete, Modifiers::NONE);
    h.render();
    let after_delete = project_map(&h, &key_a);
    assert_eq!(
        map_model::graphic_cell(&after_delete, &ground_key, 4, 4),
        None
    );
    assert_eq!(
        map_model::graphic_cell(&after_delete, &ground_key, 5, 4),
        None
    );
    // Copy/cut/delete/paste use every layer by default, including hidden ones.
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Graphic(ground_key.clone()),
            visible: false,
        },
    );
    send_edit(&mut h, &doc_a, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc_a, (1, 1), (2, 2));
    focus_view(&mut h, &doc_a);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    h.render();
    let all_layers = h.app().clipboard.clone().expect("clipboard");
    assert!(
        all_layers
            .layers
            .iter()
            .any(|layer| layer.layer_id() == LayerId::Graphic(ground_key.clone())),
        "a hidden layer is copied by default (All Layers)"
    );
    // The explicit Visible Layers scope still skips hidden layers.
    send_edit(
        &mut h,
        &doc_a,
        MapEditMsg::SetClipboardScope {
            scope: clipboard::ClipboardScope::VisibleLayers,
        },
    );
    focus_view(&mut h, &doc_a);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    h.render();
    let visible_only = h.app().clipboard.clone().expect("clipboard");
    assert!(
        visible_only
            .layers
            .iter()
            .all(|layer| layer.layer_id() != LayerId::Graphic(ground_key.clone())),
        "Visible Layers scope does not copy a hidden layer"
    );
    assert!(!visible_only.layers.is_empty(), "visible layers are copied");
}

#[test]
fn m7_d_warp_history_back_forward_buttons_keys_and_mouse() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-d-history") else {
        eprintln!("skipping warp history test: test data missing");
        return;
    };
    let project = h.app().open.as_ref().expect("open").project.clone();
    let (source_key, warp_tile, dest_key, dest_tile) =
        find_visible_warp(&project).expect("a warp with an existing destination");
    assert_ne!(source_key, dest_key, "warp needs another map");
    let source_doc = DocKey::Map(source_key.clone());
    if !h.app().documents.iter().any(|doc| doc.key == source_doc) {
        m47_v1_open_map(&mut h, &source_key);
    }
    center_on(&mut h, &source_doc, warp_tile);
    let source_center = map_doc_at(&h, &source_doc).center;
    let (warp_point, rect) = tile_point(&h, &source_doc, warp_tile);
    assert!(rect.width > 0);
    h.pointer_move(warp_point);
    double_click_tile(&mut h, &source_doc, warp_tile);
    h.render();
    let dest_doc = DocKey::Map(dest_key.clone());
    assert_eq!(
        map_doc_at(&h, &dest_doc).center,
        dest_tile,
        "destination centered on warp target"
    );
    let dock = h.app().dock;
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(dest_doc.panel_id().as_str())
    );
    assert!(h.app().nav_history.can_back());
    assert!(!h.app().nav_history.can_forward());
    // Main-toolbar Back button returns to the source map.
    click_toolbar_button(&mut h, crate::shell::toolbar::BACK);
    h.render();
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(source_doc.panel_id().as_str()),
        "Back button returns to the source map"
    );
    assert_eq!(map_doc_at(&h, &source_doc).center, source_center);
    // Forward returns to the destination at its target tile.
    click_toolbar_button(&mut h, crate::shell::toolbar::FORWARD);
    h.render();
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(dest_doc.panel_id().as_str())
    );
    assert_eq!(map_doc_at(&h, &dest_doc).center, dest_tile);

    // Alt+Left / Alt+Right navigate history from the focused map view.
    focus_view(&mut h, &dest_doc);
    h.press_key(BevelKey::Left, Modifiers::ALT);
    h.render();
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(source_doc.panel_id().as_str())
    );
    focus_view(&mut h, &source_doc);
    h.press_key(BevelKey::Right, Modifiers::ALT);
    h.render();
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(dest_doc.panel_id().as_str())
    );

    // Mouse Back/Forward side buttons navigate too.
    focus_view(&mut h, &dest_doc);
    let (center_point, _) = tile_point(&h, &dest_doc, map_doc_at(&h, &dest_doc).center);
    h.pointer_move(center_point);
    h.mouse_button(MouseButton::Back, true);
    h.mouse_button(MouseButton::Back, false);
    h.render();
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(source_doc.panel_id().as_str()),
        "mouse Back returns to the source map"
    );
    h.mouse_button(MouseButton::Forward, true);
    h.mouse_button(MouseButton::Forward, false);
    h.render();
    assert_eq!(
        h.ui()[dock]
            .active_document_id()
            .map(str::to_owned)
            .as_deref(),
        Some(dest_doc.panel_id().as_str()),
        "mouse Forward returns to the destination map"
    );
    let _ = base_map;
}

#[test]
fn m7_d_screenshots() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-d-shots") else {
        eprintln!("skipping M7 D screenshots: test data missing");
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let map_key = find_town_map(&project).unwrap_or(base_map);
    let doc = DocKey::Map(map_key.clone());
    m47_v1_open_map(&mut h, &map_key);
    let center = map_doc_at(&h, &doc).center;
    center_on(&mut h, &doc, center);
    w2_settle_thumbs(&mut h);
    h.render();

    // 1. Isometric selection.
    send_tool(&mut h, &doc, Tool::Select);
    let from = (center.0 - 2, center.1 - 2);
    let to = (center.0 + 1, center.1);
    drag_tiles(&mut h, &doc, from, to);
    w2_settle_thumbs(&mut h);
    h.render();
    save_app_screenshot(&mut h, "m7-d-iso-selection.png");

    // 2. Floating paste preview at the hovered tile.
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    h.press_key(BevelKey::Char('v'), command_modifiers());
    h.render();
    center_on(&mut h, &doc, center);
    let (target, _) = tile_point(&h, &doc, (center.0 + 2, center.1 + 1));
    h.pointer_move(target);
    h.render();
    save_app_screenshot(&mut h, "m7-d-paste-preview.png");
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    h.render();
}

#[test]
fn m7_d_select_tool_hint_deselect_context_menu_and_edit_menu() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("m7-d-select-ui") else {
        eprintln!("skipping map select UI test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let (ground_key, _grid_key, _npc_layer, _grid_value, _npc_ref) =
        setup_map_content(&mut h, &doc, &key, 6, 6);
    center_on(&mut h, &doc, (3, 3));
    send_tool(&mut h, &doc, Tool::Select);
    let status = map_doc_at(&h, &doc).status;
    let expected_hint = format!("{} · Layers: All Layers", crate::map_doc::SELECT_HINT);
    let strip = h.ui()[status]
        .text(crate::map_doc::PANEL_SPECIALS)
        .unwrap_or("")
        .to_owned();
    assert!(
        strip.starts_with("Drag to select")
            && h.ui().text_size(&strip, false).width
                <= h.widget_rect(status).expect("map status strip").width,
        "Select tool shows a fitting short hint in the map strip: {strip:?}"
    );
    let main = h.app().status;
    assert_eq!(
        h.ui()[main].text(0),
        Some(expected_hint.as_str()),
        "the main status bar shows the full select hint with the copy scope"
    );

    // A plain click selects one tile.
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    assert!(map_doc_at(&h, &doc).edit.selection.is_some());
    let (outside, _) = tile_point(&h, &doc, (5, 5));
    h.click(outside);
    h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection::single((5, 5))),
        "a plain click selects one tile"
    );

    // Esc deselects too.
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    assert!(map_doc_at(&h, &doc).edit.selection.is_some());
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    h.render();
    assert!(
        map_doc_at(&h, &doc).edit.selection.is_none(),
        "Esc deselects"
    );

    // Right-click inside the selection offers Copy / Cut / Paste / Delete plus
    // the normal tile entries.
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection::from_corners((1, 1), (2, 2)))
    );
    let (inside, _) = tile_point(&h, &doc, (1, 1));
    h.right_click(inside);
    h.render();
    let items: Vec<String> = h
        .menu_items()
        .into_iter()
        .map(|(caption, _)| caption)
        .collect();
    for expected in ["Copy", "Cut", "Paste", "Delete", "Brush", "Copy Ground"] {
        assert!(
            items.iter().any(|caption| caption.starts_with(expected)),
            "selection context menu contains {expected}: {items:?}"
        );
    }
    m47_v1_close_menus(&mut h);

    // Edit menu commands work on the map selection.
    h.send(Msg::Menu(MenuMsg::Copy));
    h.render();
    assert!(
        h.app().clipboard.is_some(),
        "Edit > Copy copies the selection"
    );
    h.send(Msg::Menu(MenuMsg::Paste));
    h.render();
    assert!(
        map_doc_at(&h, &doc).edit.paste_preview.is_some(),
        "Edit > Paste starts the paste preview"
    );
    h.send(Msg::Menu(MenuMsg::SelectNone));
    h.render();
    assert!(
        map_doc_at(&h, &doc).edit.selection.is_none(),
        "Edit > Select None clears the selection"
    );
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    let before_cut = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&before_cut, &ground_key, 1, 1),
        Some(5)
    );
    h.send(Msg::Menu(MenuMsg::Cut));
    h.render();
    let after_cut = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&after_cut, &ground_key, 1, 1),
        None,
        "Edit > Cut clears the selected cells"
    );
    h.send(Msg::Menu(MenuMsg::SelectNone));
    h.render();
    drag_tiles(&mut h, &doc, (2, 1), (2, 2));
    h.send(Msg::Menu(MenuMsg::Delete));
    h.render();
    let after_delete = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&after_delete, &ground_key, 2, 1),
        None,
        "Edit > Delete clears the selected cells"
    );
}

#[test]
fn fb4_warp_follow_carries_view_and_active_layer_and_history_restores_each_view() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("fb4-warp-view") else {
        eprintln!("skipping warp view history test: test data missing");
        return;
    };
    let _ = base_map;
    let project = h.app().open.as_ref().expect("open").project.clone();
    let (source_key, warp_tile, dest_key, dest_tile) =
        find_visible_warp(&project).expect("a warp with an existing destination");
    assert_ne!(source_key, dest_key);
    let source_doc = DocKey::Map(source_key.clone());
    if !h.app().documents.iter().any(|doc| doc.key == source_doc) {
        m47_v1_open_map(&mut h, &source_key);
    }
    center_on(&mut h, &source_doc, warp_tile);
    let ground = LayerId::Graphic("ground".to_owned());
    let objects = LayerId::Graphic("objects".to_owned());
    send_edit(
        &mut h,
        &source_doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: ground.clone(),
            visible: false,
        },
    );
    h.send(Msg::View(ViewMsg::ToggleMapSpecs));
    h.render();
    send_edit(
        &mut h,
        &source_doc,
        MapEditMsg::SetActiveLayer(objects.clone()),
    );
    {
        let source = map_doc_at(&h, &source_doc);
        assert!(!source.layer_visible(0), "ground hidden in source");
        assert!(source.show_specs, "specs shown in source");
        assert_eq!(source.edit.active_layer, objects);
    }
    let (warp_point, _) = tile_point(&h, &source_doc, warp_tile);
    h.pointer_move(warp_point);
    double_click_tile(&mut h, &source_doc, warp_tile);
    h.render();
    let dest_doc = DocKey::Map(dest_key.clone());
    {
        let dest = map_doc_at(&h, &dest_doc);
        assert_eq!(dest.center, dest_tile);
        assert!(
            !dest.layer_visible(0),
            "ground stays hidden after following a warp"
        );
        assert!(
            dest.show_specs,
            "specs toggle carries to the destination map"
        );
        assert_eq!(
            dest.edit.active_layer, objects,
            "the active layer carries to the destination map"
        );
    }
    // Change the destination view, then travel Back and Forward: each entry
    // restores the view and active layer it remembered.
    send_edit(
        &mut h,
        &dest_doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: ground.clone(),
            visible: true,
        },
    );
    h.send(Msg::View(ViewMsg::ToggleMapSpecs));
    h.render();
    send_edit(
        &mut h,
        &dest_doc,
        MapEditMsg::SetActiveLayer(ground.clone()),
    );
    h.send(Msg::View(ViewMsg::MapBack));
    h.render();
    {
        let source = map_doc_at(&h, &source_doc);
        assert!(
            !source.layer_visible(0),
            "Back restores the source entry's hidden ground"
        );
        assert!(
            source.show_specs,
            "Back restores the source entry's specs toggle"
        );
        assert_eq!(
            source.edit.active_layer, objects,
            "Back restores the source active layer"
        );
    }
    h.send(Msg::View(ViewMsg::MapForward));
    h.render();
    {
        let dest = map_doc_at(&h, &dest_doc);
        assert!(
            dest.layer_visible(0),
            "Forward restores the destination entry's visible ground"
        );
        assert!(
            !dest.show_specs,
            "Forward restores the destination entry's specs toggle"
        );
        assert_eq!(
            dest.edit.active_layer, ground,
            "Forward restores the destination active layer"
        );
    }
}

// ---------------------------------------------------------------------------
// r2-mapbuild: selection move/copy, click, Select All, paste and mirror
// ---------------------------------------------------------------------------

#[test]
fn r2_mb_selection_drag_move_copy_click_and_select_all() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-select-drag") else {
        eprintln!("skipping r2 map selection drag test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let (ground_key, _grid_key, npc_layer, _grid_value, _npc_ref) =
        setup_map_content(&mut h, &doc, &key, 6, 6);
    let schema = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .map_schema()
        .unwrap()
        .clone();
    let npc_def = entity_layer_by_role(&schema, "npc_spawn").unwrap().clone();
    center_on(&mut h, &doc, (3, 3));
    send_tool(&mut h, &doc, Tool::Select);

    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    let before = project_map(&h, &key);
    let undo_before = h.app().documents[doc_index(&h, &doc)].undo.len();

    // Dragging inside moves the contents (tiles, spec and entity) in one step.
    drag_tiles(&mut h, &doc, (1, 1), (3, 3));
    let moved = project_map(&h, &key);
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 1, 1), None);
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 3, 3), Some(5));
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 4, 3), Some(6));
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 3, 4), Some(7));
    let moved_entities = map_model::entity_cell_records(&moved, &npc_def, 3, 4);
    assert_eq!(moved_entities.len(), 1, "entity moved with the selection");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.len(),
        undo_before + 1,
        "move is one undo step"
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 3,
            y0: 3,
            x1: 4,
            y1: 4
        }),
        "selection follows the moved contents"
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_map(&h, &key), before, "undo restores the moved map");
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Undid: Move selection"),
        "undo names a move"
    );

    // Ctrl+drag copies the contents and keeps the source.
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    h.hold(Modifiers::CTRL);
    drag_tiles(&mut h, &doc, (1, 2), (3, 3));
    h.hold(Modifiers::NONE);
    let copied_map = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&copied_map, &ground_key, 1, 1),
        Some(5),
        "Ctrl+drag leaves the source tiles"
    );
    assert_eq!(
        map_model::graphic_cell(&copied_map, &ground_key, 3, 2),
        Some(5),
        "Ctrl+drag copies to the destination (delta 2,1)"
    );
    assert_eq!(
        map_model::entity_cell_records(&copied_map, &npc_def, 3, 3).len(),
        1,
        "Ctrl+drag copies entities"
    );
    let undo_copied = h.app().documents[doc_index(&h, &doc)].undo.cursor();
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_map(&h, &key), before, "undo copy is one step");
    assert_eq!(
        h.app().documents[doc_index(&h, &doc)].undo.cursor(),
        undo_copied - 1
    );
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Undid: Copy selection"),
        "undo menu/status names a copy drag"
    );

    // Moving a selection by one tile overlaps its old area and still works as
    // one undo step.
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    let overlap = project_map(&h, &key);
    assert_eq!(map_model::graphic_cell(&overlap, &ground_key, 1, 1), None);
    assert_eq!(
        map_model::graphic_cell(&overlap, &ground_key, 2, 2),
        Some(5)
    );
    assert_eq!(
        map_model::graphic_cell(&overlap, &ground_key, 3, 2),
        Some(6)
    );
    assert_eq!(
        map_model::graphic_cell(&overlap, &ground_key, 2, 3),
        Some(7)
    );
    assert_eq!(map_model::graphic_cell(&overlap, &ground_key, 3, 3), None);
    assert_eq!(
        map_model::entity_cell_records(&overlap, &npc_def, 2, 3).len(),
        1,
        "an overlapping move moves its entities too"
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 2,
            y0: 2,
            x1: 3,
            y1: 3
        })
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key),
        before,
        "undo restores an overlapping move as one step"
    );

    // A click selects exactly one tile.
    let (point, _) = tile_point(&h, &doc, (5, 5));
    h.click(point);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection::single((5, 5))),
        "a click selects one tile"
    );

    // Ctrl+A selects the whole map (every tile 0..=width, 0..=height).
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('a'), command_modifiers());
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 0,
            y0: 0,
            x1: 6,
            y1: 6
        }),
        "Ctrl+A selects the whole map"
    );

    // A small handle still resizes a selection.
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    let selection = map_doc_at(&h, &doc).edit.selection.unwrap();
    let viewport = map_doc_at(&h, &doc).viewport;
    let rect = h.widget_rect(viewport).expect("viewport");
    let handles = select::handle_screen_positions(selection, map_doc_at(&h, &doc));
    let (_, (hx, hy)) = handles
        .iter()
        .find(|(handle, _)| *handle == select::Handle::TopLeft)
        .expect("top-left handle");
    let target = tile_point(&h, &doc, (0, 0)).0;
    h.pointer_move(Point::new(rect.x + *hx, rect.y + *hy));
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(target);
    h.mouse_button(MouseButton::Left, false);
    h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 0,
            y0: 0,
            x1: 2,
            y1: 2
        }),
        "dragging a small handle resizes the selection"
    );
    let _ = npc_layer;
}

#[test]
fn r2_mb_paste_skips_empty_exact_replace_shift_click_and_right_click_cancel() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-paste") else {
        eprintln!("skipping r2 map paste test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
    // 3×1 selection: a normal tile, an absent cell and an explicit Ground 0.
    send_command(
        &mut h,
        &doc,
        Command::Composite(vec![
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 1,
                y: 1,
                old: None,
                new: Some(5),
            },
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 3,
                y: 1,
                old: None,
                new: Some(0),
            },
            // Existing destination cells: overwritten by tile or blank, and
            // the empty source cell must leave (2,3) alone by default.
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 1,
                y: 3,
                old: None,
                new: Some(10),
            },
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 2,
                y: 3,
                old: None,
                new: Some(11),
            },
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 3,
                y: 3,
                old: None,
                new: Some(12),
            },
            // A second destination row for Shift+click / right-click checks.
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 2,
                y: 5,
                old: None,
                new: Some(13),
            },
        ]),
    );
    center_on(&mut h, &doc, (3, 3));
    send_tool(&mut h, &doc, Tool::Select);
    drag_tiles(&mut h, &doc, (1, 1), (3, 1));
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 1,
            y0: 1,
            x1: 3,
            y1: 1
        })
    );
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    let _ = h.render();

    // Paste skips the empty middle cell by default, keeps the explicit 0.
    h.press_key(BevelKey::Char('v'), command_modifiers());
    let _ = h.render();
    let (target, _) = tile_point(&h, &doc, (1, 3));
    h.pointer_move(target);
    h.click(target);
    let _ = h.render();
    let after_default = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&after_default, &ground_key, 1, 3),
        Some(5)
    );
    assert_eq!(
        map_model::graphic_cell(&after_default, &ground_key, 2, 3),
        Some(11),
        "paste skips empty cells by default"
    );
    assert_eq!(
        map_model::graphic_cell(&after_default, &ground_key, 3, 3),
        Some(0),
        "an explicit Ground 0 is pasted as a blank tile, not skipped"
    );
    let status_label = h.app().status;
    let status_text = h.ui()[status_label].text(0).unwrap_or("").to_owned();
    assert!(
        status_text.contains("skipped empty cells"),
        "paste says when empty cells were skipped: {status_text:?}"
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 1,
            y0: 3,
            x1: 3,
            y1: 3
        }),
        "the pasted area is selected afterwards"
    );

    // Exact Replace clears the empty destination cell too.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetPasteExactReplace { exact: true },
    );
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('v'), command_modifiers());
    let _ = h.render();
    h.pointer_move(target);
    h.click(target);
    let _ = h.render();
    let after_exact = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&after_exact, &ground_key, 2, 3),
        None,
        "Exact Replace clears an empty source cell's destination"
    );

    // Shift+click keeps the paste active for another placement.
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('v'), command_modifiers());
    let _ = h.render();
    let (other, _) = tile_point(&h, &doc, (1, 5));
    h.hold(Modifiers::SHIFT);
    h.click(other);
    h.hold(Modifiers::NONE);
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).edit.paste_preview.is_some(),
        "Shift+click keeps the paste active"
    );
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), &ground_key, 2, 5),
        None,
        "Exact Replace applied to the Shift+click paste"
    );

    // Right-dragging while a paste is floating pans the map and keeps the paste.
    let camera_before = map_doc_at(&h, &doc).camera;
    h.pointer_move(other);
    h.mouse_button(MouseButton::Right, true);
    h.pointer_move(Point::new(other.x + 45, other.y + 22));
    h.mouse_button(MouseButton::Right, false);
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).edit.paste_preview.is_some(),
        "right-drag pans without canceling the paste"
    );
    assert_ne!(
        map_doc_at(&h, &doc).camera,
        camera_before,
        "right-drag panned the map"
    );
    assert!(
        h.menu_items().is_empty(),
        "right-drag does not open a context menu"
    );
    // Right-click cancels the floating paste and does not open the tile menu.
    let (cancel_point, _) = tile_point(&h, &doc, (3, 5));
    h.right_click(cancel_point);
    let _ = h.render();
    assert!(
        map_doc_at(&h, &doc).edit.paste_preview.is_none(),
        "right-click cancels the paste"
    );
    assert!(
        h.menu_items().is_empty(),
        "canceling the paste does not open the context menu"
    );
    // The next right-click opens the normal tile menu again.
    let (menu_point, _) = tile_point(&h, &doc, (3, 5));
    h.right_click(menu_point);
    let _ = h.render();
    assert!(
        !h.menu_items().is_empty(),
        "right-click opens the context menu after canceling a paste"
    );
    m47_v1_close_menus(&mut h);
}

#[test]
fn r2_mb_mirror_turns_tiles_directions_and_wall_layers() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-mirror") else {
        eprintln!("skipping r2 map mirror test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
    let (down_wall, right_wall) =
        crate::map_edit::mirror::wall_layers(&schema).expect("wall layers in map schema");
    let grid_def = schema.map.as_ref().unwrap().grid_layers[0].clone();
    let grid_key = grid_def.key.clone();
    let chair_down = schema
        .enum_def(&grid_def.enum_name)
        .and_then(|def| def.value("chair_down"))
        .expect("chair_down spec");
    let chair_right = schema
        .enum_def(&grid_def.enum_name)
        .and_then(|def| def.value("chair_right"))
        .expect("chair_right spec");
    let npc_def = entity_layer_by_role(&schema, "npc_spawn").unwrap().clone();
    let npc_key = project
        .tables
        .get("npcs")
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    let mut spawn = map_model::entity_record(
        &schema,
        &npc_def.key,
        &[
            ("npc", Value::Ref(RefValue::Key(npc_key))),
            ("x", Value::Int(1)),
            ("y", Value::Int(1)),
            ("spawn_type", Value::Enum("static".into())),
            ("time", Value::Int(0)),
            ("amount", Value::Int(1)),
        ],
    );
    map_model::set_entity_coord(&npc_def, &mut spawn, 1, 1);
    let mut commands = vec![
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x: 1,
            y: 1,
            old: None,
            new: Some(5),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x: 2,
            y: 1,
            old: None,
            new: Some(6),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x: 1,
            y: 2,
            old: None,
            new: Some(7),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x: 2,
            y: 2,
            old: None,
            new: Some(0),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: down_wall.clone(),
            x: 1,
            y: 1,
            old: None,
            new: Some(4),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: right_wall.clone(),
            x: 1,
            y: 1,
            old: None,
            new: Some(5),
        },
        Command::SetMapGridTile {
            key: key.clone(),
            layer: grid_key.clone(),
            x: 1,
            y: 1,
            old: None,
            new: Some(Value::Enum("chair_down".into())),
        },
        Command::SetMapEntities {
            key: key.clone(),
            layer: npc_def.key.clone(),
            x: 1,
            y: 1,
            old: Vec::new(),
            new: vec![(0, spawn)],
        },
    ];
    commands.shrink_to_fit();
    send_command(&mut h, &doc, Command::Composite(commands));
    center_on(&mut h, &doc, (2, 2));
    send_tool(&mut h, &doc, Tool::Select);
    drag_tiles(&mut h, &doc, (1, 1), (2, 2));
    let before = project_map(&h, &key);

    focus_view(&mut h, &doc);
    h.press_key(
        BevelKey::Char('h'),
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
    );
    let _ = h.render();
    let mirrored = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 1, 1),
        Some(5)
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 2, 1),
        Some(7)
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 1, 2),
        Some(6)
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 2, 2),
        Some(0),
        "explicit Ground 0 survives a mirror as 0, not absent"
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &down_wall, 1, 1),
        Some(5),
        "Left-Right swaps down wall into right wall's half"
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &right_wall, 1, 1),
        Some(4),
        "Left-Right swaps the wall layers"
    );
    let spec = map_model::grid_cell(&mirrored, &grid_key, 1, 1);
    assert_eq!(
        spec,
        Some(Value::Enum("chair_right".into())),
        "chair_down (spec {chair_down}) turns into chair_right ({chair_right})"
    );
    let spawn_record = map_model::entity_cell_records(&mirrored, &npc_def, 1, 1)
        .into_iter()
        .next()
        .expect("mirrored NPC spawn");
    assert_eq!(
        map_model::entity_direction(&npc_def, &spawn_record),
        Some(3),
        "a Down-facing static NPC becomes Right-facing"
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_map(&h, &key), before, "mirror is one undo step");
    let status = h.app().status;
    assert_eq!(
        h.ui()[status].text(0),
        Some("Undid: Mirror selection"),
        "undo names a mirror"
    );

    // Top-bottom also swaps the wall layers and turns Down into Left.
    focus_view(&mut h, &doc);
    h.press_key(
        BevelKey::Char('j'),
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
    );
    let _ = h.render();
    let flipped = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&flipped, &ground_key, 2, 2),
        Some(5)
    );
    assert_eq!(
        map_model::graphic_cell(&flipped, &ground_key, 1, 1),
        Some(0)
    );
    assert_eq!(
        map_model::graphic_cell(&flipped, &down_wall, 2, 2),
        Some(5),
        "Top-Bottom swaps the right wall into the down wall layer"
    );
    assert_eq!(
        map_model::graphic_cell(&flipped, &right_wall, 2, 2),
        Some(4),
        "Top-Bottom swaps the down wall into the right wall layer"
    );
    assert_eq!(
        map_model::grid_cell(&flipped, &grid_key, 2, 2),
        Some(Value::Enum("chair_left".into())),
        "chair_down turns into chair_left under Top-Bottom"
    );
    let flipped_spawn = map_model::entity_cell_records(&flipped, &npc_def, 2, 2)
        .into_iter()
        .next()
        .expect("Top-Bottom mirrored NPC is at the swapped corner");
    assert_eq!(
        map_model::entity_direction(&npc_def, &flipped_spawn),
        Some(1),
        "a Down-facing static NPC becomes Left-facing under Top-Bottom"
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key),
        before,
        "Top-Bottom mirror is one undo step"
    );

    // Mirror the floating paste preview: same transformations, no map change.
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    let _ = h.render();
    h.press_key(BevelKey::Char('v'), command_modifiers());
    let _ = h.render();
    assert!(map_doc_at(&h, &doc).edit.paste_preview.is_some());
    send_edit(&mut h, &doc, MapEditMsg::MirrorLeftRight);
    assert_eq!(
        project_map(&h, &key),
        before,
        "preview mirror leaves the map alone"
    );
    let preview_clip = map_doc_at(&h, &doc)
        .edit
        .paste_clipboard
        .clone()
        .expect("paste clipboard");
    let ground_cells = preview_clip
        .layers
        .iter()
        .find_map(|layer| match layer {
            clipboard::ClipboardLayer::Graphic { key, cells } if key == &ground_key => {
                Some(cells.clone())
            }
            _ => None,
        })
        .expect("ground clipboard");
    assert_eq!(
        ground_cells,
        vec![Some(5), Some(7), Some(6), Some(0)],
        "mirrored clipboard swaps the tile axes"
    );
    let right_cells = preview_clip.layers.iter().find_map(|layer| match layer {
        clipboard::ClipboardLayer::Graphic { key, cells } if key == &ground_key => None,
        clipboard::ClipboardLayer::Graphic { key, cells } if key == &right_wall => {
            Some(cells.clone())
        }
        _ => None,
    });
    assert_eq!(
        right_cells,
        Some(vec![Some(4), None, None, None]),
        "mirrored clipboard swaps wall layers"
    );
    send_edit(&mut h, &doc, MapEditMsg::CancelPaste);
}

// ---------------------------------------------------------------------------
// r2-mapbuild review: overlap, exact move, previews, handles and mirror scope
// ---------------------------------------------------------------------------

#[test]
fn r2_mb_overlapping_move_keeps_repeated_tiles_specs_and_entity_indices() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-overlap-move") else {
        eprintln!("skipping overlapping move test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
    let grid_def = schema.map.as_ref().unwrap().grid_layers[0].clone();
    let grid_key = grid_def.key.clone();
    let npc_def = entity_layer_by_role(&schema, "npc_spawn").unwrap().clone();
    let npc_key = project
        .tables
        .get("npcs")
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    let make_spawn = |x: i32| {
        let mut record = map_model::entity_record(
            &schema,
            &npc_def.key,
            &[("npc", Value::Ref(RefValue::Key(npc_key.clone())))],
        );
        map_model::set_entity_coord(&npc_def, &mut record, x, 1);
        record
    };
    let mut commands = Vec::new();
    for x in 1..=3 {
        commands.push(Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x,
            y: 1,
            old: None,
            new: Some(5),
        });
        commands.push(Command::SetMapGridTile {
            key: key.clone(),
            layer: grid_key.clone(),
            x,
            y: 1,
            old: None,
            new: Some(Value::Enum("chair_down".into())),
        });
        commands.push(Command::SetMapEntities {
            key: key.clone(),
            layer: npc_def.key.clone(),
            x,
            y: 1,
            old: Vec::new(),
            new: vec![(x as usize - 1, make_spawn(x))],
        });
    }
    send_command(&mut h, &doc, Command::Composite(commands));
    center_on(&mut h, &doc, (3, 1));
    send_tool(&mut h, &doc, Tool::Select);
    let before = project_map(&h, &key);
    drag_tiles(&mut h, &doc, (1, 1), (3, 1));
    // Move the three identical cells one tile right; two destinations overlap.
    drag_tiles(&mut h, &doc, (1, 1), (2, 1));
    let moved = project_map(&h, &key);
    for x in 2..=4 {
        assert_eq!(
            map_model::graphic_cell(&moved, &ground_key, x, 1),
            Some(5),
            "repeated grass survives at column {x}"
        );
        assert_eq!(
            map_model::grid_cell(&moved, &grid_key, x, 1),
            Some(Value::Enum("chair_down".into())),
            "repeated spec survives at column {x}"
        );
        assert_eq!(
            map_model::entity_cell_records(&moved, &npc_def, x, 1).len(),
            1,
            "entity survives at column {x}"
        );
    }
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 1, 1), None);
    assert_eq!(
        map_model::entity_layer_records(&moved, &npc_def.key).len(),
        3,
        "no entity is lost or duplicated"
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key),
        before,
        "one undo restores the overlap"
    );
}

#[test]
fn r2_mb_move_skips_empty_by_default_and_exact_replaces_with_preview_and_esc() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-move-exact") else {
        eprintln!("skipping move exact test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
    send_command(
        &mut h,
        &doc,
        Command::Composite(vec![
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 1,
                y: 1,
                old: None,
                new: Some(5),
            },
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 4,
                y: 1,
                old: None,
                new: Some(9),
            },
        ]),
    );
    center_on(&mut h, &doc, (3, 1));
    send_tool(&mut h, &doc, Tool::Select);

    // Default move skips the empty (2,1) cell, so (4,1) keeps 9.
    drag_tiles(&mut h, &doc, (1, 1), (2, 1));
    drag_tiles(&mut h, &doc, (1, 1), (3, 1));
    let moved = project_map(&h, &key);
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 1, 1), None);
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 2, 1), None);
    assert_eq!(map_model::graphic_cell(&moved, &ground_key, 3, 1), Some(5));
    assert_eq!(
        map_model::graphic_cell(&moved, &ground_key, 4, 1),
        Some(9),
        "moving an empty cell does not erase the destination by default"
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();

    // Exact Replace clears the destination under the empty source cell.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetPasteExactReplace { exact: true },
    );
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc, (1, 1), (2, 1));
    drag_tiles(&mut h, &doc, (1, 1), (3, 1));
    let exact = project_map(&h, &key);
    assert_eq!(map_model::graphic_cell(&exact, &ground_key, 3, 1), Some(5));
    assert_eq!(
        map_model::graphic_cell(&exact, &ground_key, 4, 1),
        None,
        "Exact Replace clears under the empty source cell"
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetPasteExactReplace { exact: false },
    );

    // While dragging, the moved contents show in a paste preview, and Esc
    // cancels the drag and restores the selection.
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc, (1, 1), (2, 1));
    let before_drag = project_map(&h, &key);
    center_on(&mut h, &doc, (2, 1));
    let (p1, _) = tile_point(&h, &doc, (1, 1));
    let (p2, _) = tile_point(&h, &doc, (3, 1));
    h.pointer_move(p1);
    h.mouse_button(MouseButton::Left, true);
    h.pointer_move(p2);
    let _ = h.render();
    let preview = map_doc_at(&h, &doc)
        .edit
        .paste_preview
        .expect("move drag shows a paste preview");
    assert_eq!(preview.tile, Some((3, 1)));
    assert!(map_doc_at(&h, &doc).edit.paste_clipboard.is_some());
    h.press_key(BevelKey::Escape, Modifiers::NONE);
    let _ = h.render();
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection::from_corners((1, 1), (2, 1))),
        "Esc restores the selection"
    );
    assert!(map_doc_at(&h, &doc).edit.selection_drag.is_none());
    assert!(map_doc_at(&h, &doc).edit.paste_preview.is_none());
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    assert_eq!(
        project_map(&h, &key),
        before_drag,
        "a canceled drag changes nothing"
    );
}

#[test]
fn r2_mb_mirror_non_square_moves_contents_follows_scope_and_refuses_overflow() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-mirror-shape") else {
        eprintln!("skipping mirror shape test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
    let (down_wall, right_wall) = crate::map_edit::mirror::wall_layers(&schema).unwrap();
    let npc_def = entity_layer_by_role(&schema, "npc_spawn").unwrap().clone();
    let npc_key = project
        .tables
        .get("npcs")
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    let mut spawn = map_model::entity_record(
        &schema,
        &npc_def.key,
        &[("npc", Value::Ref(RefValue::Key(npc_key)))],
    );
    map_model::set_entity_coord(&npc_def, &mut spawn, 2, 1);
    let mut commands = vec![
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x: 1,
            y: 1,
            old: None,
            new: Some(5),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: ground_key.clone(),
            x: 2,
            y: 1,
            old: None,
            new: Some(6),
        },
        Command::SetMapGraphicTile {
            key: key.clone(),
            layer: down_wall.clone(),
            x: 2,
            y: 1,
            old: None,
            new: Some(4),
        },
        Command::SetMapEntities {
            key: key.clone(),
            layer: npc_def.key.clone(),
            x: 2,
            y: 1,
            old: Vec::new(),
            new: vec![(0, spawn)],
        },
    ];
    commands.shrink_to_fit();
    send_command(&mut h, &doc, Command::Composite(commands));
    // Hide walls: All Layers still mirrors them; Visible Layers does not.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::ToggleLayerVisibility {
            layer: LayerId::Graphic(down_wall.clone()),
            visible: false,
        },
    );
    center_on(&mut h, &doc, (2, 1));
    send_tool(&mut h, &doc, Tool::Select);
    assert!(
        !crate::map_edit::layers::is_visible(
            map_doc_at(&h, &doc),
            &LayerId::Graphic(down_wall.clone())
        ),
        "down wall starts hidden"
    );
    let before = project_map(&h, &key);
    drag_tiles(&mut h, &doc, (1, 1), (2, 1));
    send_edit(&mut h, &doc, MapEditMsg::MirrorLeftRight);
    let mirrored = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 1, 1),
        Some(5)
    );
    assert_eq!(map_model::graphic_cell(&mirrored, &ground_key, 2, 1), None);
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 1, 2),
        Some(6)
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &down_wall, 2, 1),
        None,
        "the moved source wall is cleared"
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &right_wall, 1, 2),
        Some(4),
        "the wall swaps layers and follows the turned tile"
    );
    assert_eq!(
        map_model::entity_layer_records(&mirrored, &npc_def.key).len(),
        1,
        "a non-square mirror does not duplicate entities"
    );
    assert_eq!(
        map_model::entity_cell_records(&mirrored, &npc_def, 1, 2).len(),
        1
    );
    assert_eq!(
        map_doc_at(&h, &doc).edit.selection,
        Some(Selection {
            x0: 1,
            y0: 1,
            x1: 1,
            y1: 2
        })
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    assert_eq!(project_map(&h, &key), before);

    // Visible Layers scope leaves hidden walls untouched.
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: clipboard::ClipboardScope::VisibleLayers,
        },
    );
    send_edit(&mut h, &doc, MapEditMsg::ClearSelection);
    drag_tiles(&mut h, &doc, (1, 1), (2, 1));
    assert!(
        !crate::map_edit::layers::is_visible(
            map_doc_at(&h, &doc),
            &LayerId::Graphic(down_wall.clone())
        ),
        "down wall stays hidden after undo"
    );
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), &down_wall, 2, 1),
        Some(4),
        "undo restored the hidden wall"
    );
    send_edit(&mut h, &doc, MapEditMsg::MirrorLeftRight);
    let visible_only = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&visible_only, &ground_key, 1, 2),
        Some(6)
    );
    assert_eq!(
        map_model::graphic_cell(&visible_only, &down_wall, 2, 1),
        Some(4),
        "Visible Layers does not mirror a hidden wall"
    );
    assert_eq!(
        map_model::graphic_cell(&visible_only, &right_wall, 1, 2),
        None
    );
    focus_view(&mut h, &doc);
    h.send(Msg::Menu(MenuMsg::Undo));
    let _ = h.render();
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: clipboard::ClipboardScope::AllLayers,
        },
    );

    // A turned rectangle that cannot fit the map is refused with a message.
    let small_base = DocKey::Map(base_map.clone());
    let small_key = create_small_map(&mut h, &small_base, 4, 2);
    let small_doc = DocKey::Map(small_key.clone());
    send_command(
        &mut h,
        &small_doc,
        Command::SetMapGraphicTile {
            key: small_key.clone(),
            layer: ground_key.clone(),
            x: 1,
            y: 0,
            old: None,
            new: Some(5),
        },
    );
    center_on(&mut h, &small_doc, (2, 0));
    send_tool(&mut h, &small_doc, Tool::Select);
    let small_before = project_map(&h, &small_key);
    drag_tiles(&mut h, &small_doc, (0, 0), (3, 0));
    let selection_before = map_doc_at(&h, &small_doc).edit.selection;
    send_edit(&mut h, &small_doc, MapEditMsg::MirrorLeftRight);
    assert_eq!(project_map(&h, &small_key), small_before);
    assert_eq!(
        map_doc_at(&h, &small_doc).edit.selection,
        selection_before,
        "a refused mirror keeps the selection"
    );
    let status = h.app().status;
    let message = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        message.contains("does not fit in the map"),
        "refused mirror explains itself: {message:?}"
    );
}

#[test]
fn r2_mb_mirror_follows_exact_replace_for_new_area() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-mirror-exact") else {
        eprintln!("skipping mirror exact test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let ground_key = schema.map.as_ref().unwrap().graphic_layers[0].key.clone();
    // One wide column moved by Left-Right becomes two rows: (0, 2) is the
    // new tile outside the old area and mirrors the empty source tile (1, 1).
    send_command(
        &mut h,
        &doc,
        Command::Composite(vec![
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 0,
                y: 2,
                old: None,
                new: Some(10),
            },
            Command::SetMapGraphicTile {
                key: key.clone(),
                layer: ground_key.clone(),
                x: 1,
                y: 2,
                old: None,
                new: Some(5),
            },
        ]),
    );
    center_on(&mut h, &doc, (1, 1));
    send_tool(&mut h, &doc, Tool::Select);
    drag_tiles(&mut h, &doc, (1, 1), (1, 2));
    send_edit(&mut h, &doc, MapEditMsg::MirrorLeftRight);
    let mirrored = project_map(&h, &key);
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 0, 2),
        Some(10),
        "default Exact Replace off leaves content outside the old area under an empty mirrored cell"
    );
    assert_eq!(
        map_model::graphic_cell(&mirrored, &ground_key, 1, 2),
        Some(5),
        "the mirrored non-empty cell lands in the overlapping new area"
    );

    let exact_key = create_small_map(&mut h, &doc, 6, 6);
    let exact_doc = DocKey::Map(exact_key.clone());
    send_command(
        &mut h,
        &exact_doc,
        Command::Composite(vec![
            Command::SetMapGraphicTile {
                key: exact_key.clone(),
                layer: ground_key.clone(),
                x: 0,
                y: 2,
                old: None,
                new: Some(10),
            },
            Command::SetMapGraphicTile {
                key: exact_key.clone(),
                layer: ground_key.clone(),
                x: 1,
                y: 2,
                old: None,
                new: Some(5),
            },
        ]),
    );
    send_edit(
        &mut h,
        &exact_doc,
        MapEditMsg::SetPasteExactReplace { exact: true },
    );
    center_on(&mut h, &exact_doc, (1, 1));
    send_tool(&mut h, &exact_doc, Tool::Select);
    drag_tiles(&mut h, &exact_doc, (1, 1), (1, 2));
    send_edit(&mut h, &exact_doc, MapEditMsg::MirrorLeftRight);
    let exact = project_map(&h, &exact_key);
    assert_eq!(
        map_model::graphic_cell(&exact, &ground_key, 0, 2),
        None,
        "Exact Replace clears content outside the old area under an empty mirrored cell"
    );
    assert_eq!(map_model::graphic_cell(&exact, &ground_key, 1, 2), Some(5));
}

#[test]
fn r2_mb_handles_omit_middle_edges_on_small_selections_at_half_zoom() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-handles") else {
        eprintln!("skipping handle test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    center_on(&mut h, &doc, (3, 3));
    send_tool(&mut h, &doc, Tool::Select);
    h.send(Msg::Map(MapMsg::SetZoom {
        doc: doc.clone(),
        zoom: 50,
    }));
    let _ = h.render();
    let (point, rect) = tile_point(&h, &doc, (3, 3));
    h.click(point);
    let _ = h.render();
    let selection = map_doc_at(&h, &doc).edit.selection.expect("selection");
    let handles = select::handle_screen_positions(selection, map_doc_at(&h, &doc));
    assert_eq!(
        handles.len(),
        4,
        "only corner handles remain at 50% on one tile"
    );
    assert!(
        handles.iter().all(|(handle, _)| !matches!(
            handle,
            select::Handle::Left
                | select::Handle::Right
                | select::Handle::Top
                | select::Handle::Bottom
        )),
        "middle handles are hidden"
    );
    let local = (point.x - rect.x, point.y - rect.y);
    let drag =
        select::drag_mode_for_point(Some(selection), (3, 3), local, map_doc_at(&h, &doc), false);
    assert!(
        matches!(drag.mode, select::DragMode::MoveContents { .. }),
        "the center of a small selection still moves it"
    );
    let large = Selection {
        x0: 1,
        y0: 1,
        x1: 3,
        y1: 3,
    };
    assert_eq!(
        select::handle_view_positions(large, 100).len(),
        8,
        "a larger selection keeps all eight handles"
    );
}

#[test]
fn r2_mb_paste_with_brush_active_does_not_limit_next_stroke() {
    let Some((_temp, _hooks, mut h, base_map)) = open_fixture("r2-mb-brush-paste") else {
        eprintln!("skipping brush paste test: test data missing");
        return;
    };
    let base_doc = DocKey::Map(base_map.clone());
    let key = create_small_map(&mut h, &base_doc, 6, 6);
    let doc = DocKey::Map(key.clone());
    let (ground_key, _grid_key, _npc_layer, _grid_value, _npc_ref) =
        setup_map_content(&mut h, &doc, &key, 6, 6);
    center_on(&mut h, &doc, (3, 3));
    send_tool(&mut h, &doc, Tool::Select);
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetActiveLayer(LayerId::Graphic(ground_key.clone())),
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SetClipboardScope {
            scope: clipboard::ClipboardScope::ActiveLayer,
        },
    );
    send_edit(
        &mut h,
        &doc,
        MapEditMsg::SelectGraphicTile {
            layer: ground_key.clone(),
            graphic: 5,
        },
    );
    drag_tiles(&mut h, &doc, (1, 1), (1, 1));
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('c'), command_modifiers());
    let _ = h.render();
    send_tool(&mut h, &doc, Tool::Brush);
    focus_view(&mut h, &doc);
    h.press_key(BevelKey::Char('v'), command_modifiers());
    let _ = h.render();
    let (target, _) = tile_point(&h, &doc, (4, 4));
    h.pointer_move(target);
    h.click(target);
    let _ = h.render();
    assert_eq!(map_doc_at(&h, &doc).edit.tool, Tool::Brush);
    assert!(map_doc_at(&h, &doc).edit.selection.is_some());
    let status = h.app().status;
    let paste_status = h.ui()[status].text(0).unwrap_or("").to_owned();
    assert!(
        !paste_status.contains("skipped empty cells"),
        "a full-cell paste does not claim empty cells were skipped: {paste_status:?}"
    );
    // The next brush stroke outside the pasted selection still paints.
    let (paint, _) = tile_point(&h, &doc, (1, 5));
    h.pointer_move(paint);
    h.mouse_button(MouseButton::Left, true);
    h.mouse_button(MouseButton::Left, false);
    let _ = h.render();
    assert_eq!(
        map_model::graphic_cell(&project_map(&h, &key), &ground_key, 1, 5),
        Some(5),
        "the pasted selection does not restrict the Brush"
    );
}

#[test]
fn r2_mb_mirror_commands_are_grey_without_selection_or_paste_and_use_new_shortcut() {
    use crate::shell::commands::{CommandAvailability, CommandId, command_enabled, spec_for};
    let mut availability = CommandAvailability {
        active_map: true,
        ..Default::default()
    };
    assert!(!command_enabled(CommandId::MirrorLeftRight, &availability));
    assert!(!command_enabled(CommandId::MirrorTopBottom, &availability));
    assert!(command_enabled(CommandId::SelectAll, &availability));
    availability.has_map_selection = true;
    assert!(command_enabled(CommandId::MirrorLeftRight, &availability));
    assert!(command_enabled(CommandId::MirrorTopBottom, &availability));
    availability.has_map_selection = false;
    availability.has_map_paste = true;
    assert!(command_enabled(CommandId::MirrorTopBottom, &availability));
    let top_bottom = spec_for(CommandId::MirrorTopBottom);
    let shortcut = top_bottom.shortcut.expect("Mirror Top-Bottom shortcut");
    assert_eq!(shortcut.key, bevel::Key::Char('j'));
    assert!(shortcut.modifiers.ctrl && shortcut.modifiers.shift);
    let left_right = spec_for(CommandId::MirrorLeftRight);
    assert_eq!(
        left_right.shortcut.expect("Mirror Left-Right shortcut").key,
        bevel::Key::Char('h')
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_largest_map_select_actions_release() {
    use std::time::Instant;
    let Some((_temp, _hooks, mut h, _base_map)) = open_fixture("r2-mb-perf-select") else {
        eprintln!("skipping perf_largest_map_select_actions_release: test data missing");
        return;
    };
    let project = h.app().open.as_ref().unwrap().project.clone();
    let schema = project.map_schema().unwrap().clone();
    let (largest_key, _) = project
        .map_documents
        .iter()
        .map(|(key, map)| {
            (
                key.clone(),
                (i64::from(map_model::map_width(map, &schema)) + 1)
                    * (i64::from(map_model::map_height(map, &schema)) + 1),
            )
        })
        .max_by_key(|(_, area)| *area)
        .expect("a map");
    let doc = m47_v1_open_map(&mut h, &largest_key);
    let _ = h.render();
    let selection = Selection {
        x0: 0,
        y0: 0,
        x1: map_model::map_width(project.map_documents.get(&largest_key).unwrap(), &schema),
        y1: map_model::map_height(project.map_documents.get(&largest_key).unwrap(), &schema),
    };
    let map = &project.map_documents[&largest_key];
    let view = map_doc_at(&h, &doc);
    let scope = clipboard::ClipboardScope::AllLayers;
    let start = Instant::now();
    let (clipboard, _) = clipboard::extract_clipboard_scoped(view, &schema, map, selection, scope)
        .expect("whole map clipboard");
    perf_budget(
        "copy whole largest map",
        start.elapsed().as_secs_f64() * 1000.0,
        250.0,
        true,
    );
    let start = Instant::now();
    let _clear = clipboard::build_clear_command(&project, &largest_key, view, selection, scope);
    perf_budget(
        "cut whole largest map",
        start.elapsed().as_secs_f64() * 1000.0,
        250.0,
        true,
    );
    let start = Instant::now();
    let _move = clipboard::build_paste_command_final(
        &project,
        &largest_key,
        &schema,
        map,
        &clipboard,
        (1, 0),
        false,
        Some(selection),
    );
    perf_budget(
        "move whole largest map",
        start.elapsed().as_secs_f64() * 1000.0,
        250.0,
        true,
    );
    let start = Instant::now();
    let mirrored = crate::map_edit::mirror::mirror_selection_command(
        &project,
        &schema,
        &largest_key,
        map,
        view,
        selection,
        scope,
        false,
        true,
    );
    assert!(mirrored.is_ok(), "mirroring the whole largest map fits");
    perf_budget(
        "mirror whole largest map",
        start.elapsed().as_secs_f64() * 1000.0,
        250.0,
        true,
    );
}
