//! R12: map layers, tile types and map objects in the schema editor.

use super::harness::*;
use crate::msg::SchemaMsg;

fn settle(h: &mut Harness<App>) {
    h.paint();
    h.paint();
}

fn schema_state<'a>(h: &'a Harness<App>, doc: &DocKey) -> &'a crate::schema_doc::SchemaDoc {
    h.app()
        .documents
        .iter()
        .find(|document| &document.key == doc)
        .and_then(|document| document.schema_doc.as_ref())
        .expect("schema document open")
}

fn send_schema(h: &mut Harness<App>, message: SchemaMsg) {
    h.send(Msg::Schema(message));
    h.paint();
    h.paint();
}

fn tab(h: &mut Harness<App>, doc: &DocKey, index: usize) {
    send_schema(
        h,
        SchemaMsg::TabSelected {
            doc: doc.clone(),
            index,
        },
    );
}

#[test]
fn r12_ui_layers_add_picture_objects_field_and_tile_type() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-ui-add", 1024, 768)
    else {
        eprintln!("skipping r12_ui_layers_add_picture_objects_field_and_tile_type: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);

    // Add Picture Layer with a name through the modal dialog.
    let add_picture = schema_state(&h, &doc)
        .layers
        .as_ref()
        .expect("layers page")
        .add_picture_btn;
    h.click_widget(add_picture);
    settle(&mut h);
    let (name_edit, ok) = {
        let dialog = schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .dialog
            .as_ref()
            .expect("picture dialog");
        (dialog.name_edit, dialog.ok)
    };
    assert!(h.has_focus(name_edit), "name box focused");
    h.type_text("Lights");
    settle(&mut h);
    h.click_widget(ok);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let layer = schema.graphic_layer("lights").expect("picture layer added");
        assert_eq!(layer.label, "Lights");
        assert!(eostudio_core::schema_edit::layer_is_stored(
            schema, "lights"
        ));
        let layout = schema.layout("emf").unwrap();
        assert_eq!(
            layout.items.last().unwrap().field.as_deref(),
            Some("lights")
        );
    }

    // Add Objects, then a Radius field using the records' Add Field dialog.
    let add_objects = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .add_objects_btn;
    h.click_widget(add_objects);
    settle(&mut h);
    let ok = {
        let dialog = schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .dialog
            .as_ref()
            .expect("objects dialog");
        dialog.ok
    };
    h.type_text("Glow Orbs");
    settle(&mut h);
    h.click_widget(ok);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let layer = schema
            .entity_layer("glow_orbs")
            .expect("objects layer added");
        assert_eq!(layer.label, "Glow Orbs");
        assert_eq!(layer.fields.len(), 2);
        assert_eq!(layer.marker_color.as_deref(), Some("#e0a030"));
    }
    let add_field_btn = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .obj_addfield_btn;
    h.click_widget(add_field_btn);
    settle(&mut h);
    {
        let dialog = schema_state(&h, &doc)
            .add_field_dialog
            .as_ref()
            .expect("add field dialog");
        assert_eq!(dialog.layer.as_deref(), Some("glow_orbs"));
        assert!(h.has_focus(dialog.label_edit), "label box focused");
    }
    h.type_text("Radius");
    settle(&mut h);
    let ok = schema_state(&h, &doc).add_field_dialog.as_ref().unwrap().ok;
    h.click_widget(ok);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let layer = schema.entity_layer("glow_orbs").unwrap();
        let field = layer
            .fields
            .iter()
            .find(|field| field.name == "radius")
            .expect("radius field");
        assert_eq!(field.hints.label.as_deref(), Some("Radius"));
        assert!(eostudio_core::schema_edit::entity_field_is_stored(
            schema,
            "glow_orbs",
            "radius"
        ));
    }

    // Add Tile Type shares the TileSpec enum.
    let add_tile = schema_state(&h, &doc).layers.as_ref().unwrap().add_tile_btn;
    h.click_widget(add_tile);
    settle(&mut h);
    let ok = {
        let dialog = schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .dialog
            .as_ref()
            .expect("tile type dialog");
        dialog.ok
    };
    h.type_text("Light Source");
    settle(&mut h);
    h.click_widget(ok);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let def = schema.enum_def("TileSpec").unwrap();
        let (variant, _value) = def
            .values
            .iter()
            .find(|(_, value)| **value == 37)
            .expect("new tile type number");
        assert_eq!(variant, "light_source");
        assert_eq!(
            schema.enum_attr_str("TileSpec", variant, "label"),
            Some("Light Source")
        );
        assert_eq!(
            schema.enum_attr_str("TileSpec", variant, "color"),
            Some("#d69a48")
        );
        assert_eq!(
            schema.enum_attr_str("TileSpec", variant, "glyph"),
            Some("T")
        );
    }
    // Editing the tile type's name, colour and symbol updates the same enum.
    let tile_row = {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        schema
            .enum_def("TileSpec")
            .unwrap()
            .values
            .keys()
            .position(|variant| variant == "light_source")
            .expect("tile type row")
    };
    send_schema(
        &mut h,
        SchemaMsg::LayerTileCell {
            doc: doc.clone(),
            row: tile_row,
            col: 0,
            text: "Aura Lamp".into(),
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerTileCell {
            doc: doc.clone(),
            row: tile_row,
            col: 2,
            text: "#ffcc00".into(),
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerTileCell {
            doc: doc.clone(),
            row: tile_row,
            col: 3,
            text: "A".into(),
        },
    );
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        assert_eq!(
            schema.enum_attr_str("TileSpec", "light_source", "label"),
            Some("Aura Lamp")
        );
        assert_eq!(
            schema.enum_attr_str("TileSpec", "light_source", "color"),
            Some("#ffcc00")
        );
        assert_eq!(
            schema.enum_attr_str("TileSpec", "light_source", "glyph"),
            Some("A")
        );
    }
}

fn send_map_edit(h: &mut Harness<App>, doc: &DocKey, edit: crate::map_edit::MapEditMsg) {
    h.send(Msg::Map(MapMsg::Edit {
        doc: doc.clone(),
        edit,
    }));
    h.paint();
    h.paint();
}

fn click_map_tile(h: &mut Harness<App>, doc: &DocKey, tile: (i32, i32)) {
    h.send(Msg::Map(MapMsg::CenterOn {
        doc: doc.clone(),
        tile: Some(tile),
    }));
    h.paint();
    h.paint();
    let (local, rect) = {
        let state = m47_v1_map_doc(h, doc).expect("map document");
        let rect = h.widget_rect(state.viewport).expect("viewport rect");
        (state.tile_screen_point(tile), rect)
    };
    h.click(Point::new(rect.x + local.0, rect.y + local.1));
    h.paint();
    h.paint();
}

fn assert_map_panel_matches_schema(h: &mut Harness<App>, map_doc: &DocKey) {
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    settle(h);
    let open = h.app().open.as_ref().expect("project open");
    let schema = open.project.schema("maps").expect("maps schema").clone();
    let map_key = match map_doc {
        DocKey::Map(key) => key.clone(),
        _ => panic!("not a map document"),
    };
    let map = open
        .project
        .map_documents
        .get(&map_key)
        .expect("map")
        .clone();
    let expected: Vec<(crate::map_edit::layers::LayerId, String)> =
        crate::map_edit::layers::layer_entries(&schema, Some(&map))
            .into_iter()
            .map(|entry| (entry.id, entry.label))
            .collect();
    let (actual, canvas, spec, marker, active, active_layer) = {
        let state = m47_v1_map_doc(h, map_doc).expect("map document");
        let layers = state.layers_ui.as_ref().expect("layer panel");
        let active = layers.active_layer();
        let active_layer = state.edit.active_layer.clone();
        let canvas = h.widget_rect(layers.canvas).expect("layer canvas");
        let spec = h.widget_rect(layers.spec_slider).expect("spec slider");
        let marker = h.widget_rect(layers.marker_slider).expect("marker slider");
        (
            layers.row_names(),
            canvas,
            spec,
            marker,
            active,
            active_layer,
        )
    };
    assert_eq!(actual, expected, "panel rows match every schema layer");
    assert_eq!(
        active.as_ref(),
        Some(&active_layer),
        "active row is current"
    );
    let expected_height = crate::map_edit::layers::HEADER_HEIGHT
        + expected.len() as i32 * crate::map_edit::layers::ROW_HEIGHT;
    assert_eq!(canvas.height, expected_height, "all rows have room");
    assert!(
        spec.y > canvas.bottom(),
        "spec slider sits below the layers"
    );
    assert!(marker.y > spec.bottom(), "marker slider sits below Specs");
}

fn click_map_panel_row(h: &mut Harness<App>, map_doc: &DocKey, row: usize) {
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    settle(h);
    let (canvas, scroll) = {
        let state = m47_v1_map_doc(h, map_doc).expect("map document");
        let layers = state.layers_ui.as_ref().expect("layer panel");
        (layers.canvas, layers.scroll)
    };
    let scroll_rect = h.widget_rect(scroll).expect("layer scroll box");
    let canvas_rect = h.widget_rect(canvas).expect("layer canvas");
    let row_y = canvas_rect.y
        + crate::map_edit::layers::HEADER_HEIGHT
        + row as i32 * crate::map_edit::layers::ROW_HEIGHT
        + crate::map_edit::layers::ROW_HEIGHT / 2;
    if row_y < scroll_rect.y || row_y >= scroll_rect.bottom() {
        let want = (row_y - scroll_rect.y - scroll_rect.height / 2).max(0);
        h.ui()[scroll].set_scroll_position(Point::new(0, want));
        settle(h);
    }
    let canvas_rect = h.widget_rect(canvas).expect("layer canvas");
    let point = Point::new(
        canvas_rect.x + crate::map_edit::layers::TOGGLE_ZONE + 8,
        canvas_rect.y
            + crate::map_edit::layers::HEADER_HEIGHT
            + row as i32 * crate::map_edit::layers::ROW_HEIGHT
            + crate::map_edit::layers::ROW_HEIGHT / 2,
    );
    h.click(point);
    settle(h);
}

#[test]
fn r12_whole_way_schema_map_save_build_import() {
    let Some((mut h, temp, _hooks, project)) = open_review_project("r12-whole", 1024, 768) else {
        eprintln!("skipping r12_whole_way_schema_map_save_build_import: no test data");
        return;
    };
    let maps_schema = project.schema("maps").expect("maps schema");
    let map_key = project
        .map_documents
        .iter()
        .find(|(_, map)| {
            map.graphic_layers
                .get("ground")
                .is_some_and(|layer| !layer.rows.is_empty())
                && eostudio_core::map_model::map_width(map, maps_schema) >= 6
                && eostudio_core::map_model::map_height(map, maps_schema) >= 6
        })
        .map(|(key, _)| key.clone())
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map_key = map_key.clone();
    let map_doc = DocKey::Map(map_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    settle(&mut h);
    let schema_doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    tab(&mut h, &schema_doc, 1);

    // Add the Aura picture layer with real clicks in the modal dialog.
    let add_picture = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_picture_btn;
    h.click_widget(add_picture);
    settle(&mut h);
    let ok = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.type_text("Aura");
    settle(&mut h);
    h.click_widget(ok);
    settle(&mut h);

    // Add the Lights object layer and its Radius field.
    let add_objects = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_objects_btn;
    h.click_widget(add_objects);
    settle(&mut h);
    let ok = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.type_text("Lights");
    settle(&mut h);
    h.click_widget(ok);
    settle(&mut h);
    let add_field = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .obj_addfield_btn;
    h.click_widget(add_field);
    settle(&mut h);
    h.type_text("Radius");
    settle(&mut h);
    let ok = schema_state(&h, &schema_doc)
        .add_field_dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(&mut h);

    // Back to the already open map. The new layers appear at once.
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    settle(&mut h);
    {
        let state = m47_v1_map_doc(&h, &map_doc).expect("map doc");
        assert!(
            state
                .layer_entries
                .iter()
                .any(|entry| entry.id == crate::map_edit::layers::LayerId::Graphic("aura".into()))
        );
        assert!(
            state
                .layer_entries
                .iter()
                .any(|entry| entry.id == crate::map_edit::layers::LayerId::Entity("lights".into()))
        );
        assert!(
            state
                .edit
                .graphic_selection
                .get("aura")
                .copied()
                .unwrap_or(0)
                > 0,
            "new picture layer has a default graphic"
        );
    }
    // Paint a tile on the new picture layer.
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Graphic(
            "aura".into(),
        )),
    );
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
    );
    click_map_tile(&mut h, &map_doc, (2, 2));
    {
        let open = h.app().open.as_ref().unwrap();
        let map = &open.project.map_documents[&map_key];
        let aura = map.graphic_layers.get("aura").expect("aura layer");
        let cell = aura
            .rows
            .iter()
            .flat_map(|row| row.tiles.iter().map(move |tile| (row.y, tile)))
            .find(|(y, tile)| *y == 2 && tile.x == 2)
            .map(|(_, tile)| tile.graphic);
        assert!(cell.unwrap_or(0) > 0, "painted aura tile");
    }
    // The picture layer visibility eye toggles.
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Graphic(
            "ground".into(),
        )),
    );
    let (canvas, row_index) = {
        let state = m47_v1_map_doc(&h, &map_doc).unwrap();
        (
            state.layers_ui.as_ref().unwrap().canvas,
            state
                .layer_entries
                .iter()
                .position(|entry| {
                    entry.id == crate::map_edit::layers::LayerId::Graphic("aura".into())
                })
                .unwrap(),
        )
    };
    let rect = h.widget_rect(canvas).expect("layer list");
    let eye = Point::new(
        rect.x + crate::map_edit::layers::TOGGLE_X + 6,
        rect.y
            + crate::map_edit::layers::HEADER_HEIGHT
            + row_index as i32 * crate::map_edit::layers::ROW_HEIGHT
            + crate::map_edit::layers::ROW_HEIGHT / 2,
    );
    h.click(eye);
    settle(&mut h);
    assert!(
        !crate::map_edit::layers::is_visible(
            m47_v1_map_doc(&h, &map_doc).unwrap(),
            &crate::map_edit::layers::LayerId::Graphic("aura".into())
        ),
        "eye hides the new picture layer"
    );
    h.click(eye);
    settle(&mut h);

    // Place one Lights object with radius 5 and a visible marker.
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Entity(
            "lights".into(),
        )),
    );
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::StampInt {
            layer: "lights".into(),
            path: "radius".into(),
            value: 5,
        },
    );
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
    );
    click_map_tile(&mut h, &map_doc, (3, 3));
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let layer = schema.entity_layer("lights").expect("lights layer");
        let map = &open.project.map_documents[&map_key];
        let records = map.entity_layers.get("lights").expect("lights records");
        assert_eq!(records.len(), 1, "one light placed");
        assert_eq!(
            eostudio_core::map_model::entity_coord(&layer.fields, &records[0]),
            Some((3, 3))
        );
        assert_eq!(records[0].get("radius"), Some(&Value::Int(5)));
        let index = schema
            .map
            .as_ref()
            .unwrap()
            .entity_layers
            .iter()
            .position(|layer| layer.key == "lights")
            .unwrap();
        let vp = m47_v1_map_doc(&h, &map_doc).unwrap().viewport;
        let scene = h.ui()[vp].renderer().scene();
        assert!(
            scene.sprites.iter().any(|sprite| {
                sprite.src.gfx == 0
                    && sprite.src.id == eostudio_render::map::ENTITY_MARKER_BASE + index as u32
            }),
            "placed light draws a visible marker"
        );
        let dock = h.app().entity_list_dock.as_ref().expect("entity list dock");
        assert!(
            dock.rows.iter().any(|row| {
                row.layer_key == "lights"
                    && (row.caption.contains("Radius 5") || row.description.contains("Radius 5"))
            }),
            "placed light is listed in the Entity List"
        );
    }

    // Paint the new tile type on the Specs layer and check it draws.
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Grid(
            "specs".into(),
        )),
    );
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SelectGridValue {
            layer: "specs".into(),
            value: 37,
        },
    );
    send_map_edit(
        &mut h,
        &map_doc,
        crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
    );
    click_map_tile(&mut h, &map_doc, (4, 4));
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let map = &open.project.map_documents[&map_key];
        let value =
            eostudio_core::map_model::grid_cell(map, "specs", 4, 4).expect("painted tile type");
        assert_eq!(
            eostudio_core::map_model::enum_value_i32(schema, "TileSpec", &value),
            37
        );
        let vp = m47_v1_map_doc(&h, &map_doc).unwrap().viewport;
        let spec_ref = eostudio_render::map::spec_marker_ref(37);
        assert!(
            h.ui()[vp]
                .renderer()
                .scene()
                .sprites
                .iter()
                .any(|sprite| sprite.src == spec_ref),
            "new tile type draws its spec overlay"
        );
    }

    // Save everything with the menu command.
    h.send(Msg::Menu(MenuMsg::Save));
    let root = h.app().open.as_ref().unwrap().path.clone();
    let map_file = root.join(format!("maps/{}.toml", map_key.as_str()));
    let schema_file = root.join("schema/maps.toml");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let map_text = fs::read_to_string(&map_file).unwrap_or_default();
        let schema_text = fs::read_to_string(&schema_file).unwrap_or_default();
        if map_text.contains("[layers.aura]")
            && map_text.contains("[[lights]]")
            && map_text.contains("radius = 5")
            && schema_text.contains("key = \"aura\"")
            && schema_text.contains("key = \"lights\"")
            && schema_text.contains("name = \"radius\"")
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "project save writes the new map data"
        );
        let _ = h.wait_for_message(Duration::from_millis(50));
        h.paint();
    }
    settle(&mut h);

    // Build a Vanilla server export from the saved project.
    let root_text = root.to_string_lossy().into_owned();
    let mut built = Project::load(&NativeFs, &root_text).expect("reload saved project");
    let map_id = built
        .lock
        .table("maps")
        .and_then(|lock| lock.id_of(&map_key))
        .expect("map id");
    let output = temp.path.join("build-vanilla");
    let mut target =
        eostudio_core::project::Target::default_for(eostudio_core::project::TargetFormat::Vanilla);
    target.output = output.to_string_lossy().into_owned();
    target.server_schema = None;
    target.engines.clear();
    let mut options = eostudio_formats::build::BuildOptions::new(&NativeFs, &root_text);
    options.allow_errors = true;
    let result = eostudio_formats::build::run(&mut built, &target, &options).expect("build");
    assert!(
        result.losses.is_empty(),
        "no lost map data: {:?}",
        result.losses
    );
    let map_bytes = result
        .files
        .iter()
        .find(|file| file.path == format!("maps/{map_id:05}.emf"))
        .map(|file| file.bytes.clone())
        .expect("built map file");

    // Import into a second project with the same map schema.
    let schema_text = fs::read_to_string(&schema_file).expect("schema file");
    let known: Vec<&str> = eostudio_core::schema::presets::TABLE_NAMES.to_vec();
    let maps_schema = Schema::parse("schema/maps.toml", &schema_text, &known).expect("schema");
    let mut second = Project::from_preset("0.3.x", "Imported Second").expect("second project");
    second
        .schemas
        .insert("maps".to_owned(), maps_schema.clone());
    second
        .schema_files
        .insert("maps".to_owned(), schema_text.into_bytes());
    eostudio_formats::vanilla::import(
        &[eostudio_formats::vanilla::VanillaFile {
            path: format!("maps/{map_id:05}.emf"),
            bytes: map_bytes,
        }],
        &mut second,
    )
    .expect("import built map");
    let (imported_key, imported) = second
        .map_documents
        .iter()
        .next()
        .expect("one imported map");
    assert_eq!(second.map_documents.len(), 1);
    let _ = imported_key;
    let aura = imported
        .graphic_layers
        .get("aura")
        .expect("imported aura layer");
    assert!(
        aura.rows
            .iter()
            .any(|row| row.y == 2 && row.tiles.iter().any(|tile| tile.x == 2 && tile.graphic > 0)),
        "painted aura tile survives build and import"
    );
    let lights = imported
        .entity_layers
        .get("lights")
        .expect("imported lights layer");
    assert_eq!(lights.len(), 1);
    assert_eq!(lights[0].get("radius"), Some(&Value::Int(5)));
    let schema = second.schema("maps").unwrap();
    let def = schema.entity_layer("lights").unwrap();
    assert_eq!(
        eostudio_core::map_model::entity_coord(&def.fields, &lights[0]),
        Some((3, 3))
    );
    let spec =
        eostudio_core::map_model::grid_cell(imported, "specs", 4, 4).expect("imported tile type");
    assert_eq!(
        eostudio_core::map_model::enum_value_i32(schema, "TileSpec", &spec),
        37
    );
}

#[test]
fn r12_step0_maps_schema_pages_are_fixed() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-step0-fixed", 1024, 768)
    else {
        eprintln!("skipping r12_step0_maps_schema_pages_are_fixed: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    let (
        stored_name,
        summary_handle,
        encodings_handle,
        header_grid,
        header_rows,
        ground_bound,
        sample_count,
        sample_bytes,
    ) = {
        let state = schema_state(&h, &doc);
        let name_row = state
            .field_rows
            .iter()
            .position(|meta| meta.path.to_string() == "name")
            .expect("name field row");
        (
            state.field_stored[name_row].clone(),
            state.layout_summary,
            state.layout_encodings_summary,
            state.layout_header_grid,
            state.layout_header_field_count,
            state
                .layout_rows
                .iter()
                .any(|meta| meta.bound_field_path.as_deref() == Some("ground")),
            state.sample_record_rows.len(),
            state
                .sample_encoding
                .as_ref()
                .map(|sample| sample.bytes.clone()),
        )
    };
    assert_eq!(stored_name, "Map (EMF)");
    assert!(
        h.ui()[summary_handle].caption().contains("header entries"),
        "layout summary counts header fields"
    );
    let encodings = h.ui()[encodings_handle].caption().to_owned();
    assert!(
        encodings.contains("Map name") && encodings.contains("Sign string"),
        "named encodings are listed in plain words: {encodings}"
    );
    assert!(header_rows >= 14, "field-bound header rows are shown");
    assert!(
        ground_bound,
        "map layer layout items bind to document fields"
    );
    assert!(sample_count > 0, "maps are sample records");
    assert!(
        sample_bytes
            .as_deref()
            .is_some_and(|bytes| bytes.starts_with(b"EMF")),
        "sample includes the map header"
    );
    let _ = header_grid;
}

#[test]
fn r12_layers_page_layout_fits_900x700_and_1024x768() {
    for (width, height) in [(900, 700), (1024, 768)] {
        let Some((mut h, _temp, _hooks, _project)) =
            open_review_project(&format!("r12-layout-{width}"), width, height)
        else {
            eprintln!("skipping r12_layers_page_layout_fits: no test data");
            return;
        };
        let doc = DocKey::Schema("maps".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        tab(&mut h, &doc, 1);
        let scroll = schema_state(&h, &doc).scrolls[1];
        let rows = schema_state(&h, &doc).layers.as_ref().unwrap().rows.clone();
        for (kind, label) in [
            (crate::schema_doc::layers::LayerKind::Picture, "picture"),
            (crate::schema_doc::layers::LayerKind::Objects, "objects"),
            (
                crate::schema_doc::layers::LayerKind::TileTypes,
                "tile types",
            ),
        ] {
            let row = rows
                .iter()
                .position(|row| row.kind == kind)
                .expect("layer kind row");
            send_schema(
                &mut h,
                SchemaMsg::LayerSelect {
                    doc: doc.clone(),
                    row,
                },
            );
            settle(&mut h);
            let scroll_rect = h.widget_rect(scroll).expect("layers scroll");
            assert!(
                !h.ui()[scroll].scroll_bars().1,
                "{width}x{height} {label}: no sideways page scrollbar"
            );
            let right_limit = scroll_rect.right() - 2;
            let layers = schema_state(&h, &doc).layers.as_ref().unwrap();
            let mut handles: Vec<(&str, Option<bevel::Rect>)> = vec![
                ("layer list", h.widget_rect(layers.list)),
                ("add picture", h.widget_rect(layers.add_picture_btn)),
                ("add objects", h.widget_rect(layers.add_objects_btn)),
                ("add tile type", h.widget_rect(layers.add_tile_btn)),
                ("remove", h.widget_rect(layers.remove_btn)),
                ("up", h.widget_rect(layers.up_btn)),
                ("down", h.widget_rect(layers.down_btn)),
            ];
            match kind {
                crate::schema_doc::layers::LayerKind::Picture => {
                    handles.extend([
                        ("name", h.widget_rect(layers.pic_name_edit)),
                        ("graphics file", h.widget_rect(layers.pic_gfx_combo)),
                        ("drawn", h.widget_rect(layers.pic_pass_combo)),
                        ("position", h.widget_rect(layers.pic_align_combo)),
                        ("opacity", h.widget_rect(layers.pic_opacity_spin)),
                        ("animation", h.widget_rect(layers.pic_anim_combo)),
                        ("sample", h.widget_rect(layers.pic_sample_view)),
                        ("sample label", h.widget_rect(layers.pic_sample_label)),
                        ("advanced", h.widget_rect(layers.pic_adv_group)),
                        ("key", h.widget_rect(layers.pic_key_edit)),
                        ("order", h.widget_rect(layers.pic_order_spin)),
                        ("fill", h.widget_rect(layers.pic_fill_combo)),
                        ("icon", h.widget_rect(layers.pic_icon_btn)),
                        ("clear icon", h.widget_rect(layers.pic_icon_clear_btn)),
                        ("hide on trap", h.widget_rect(layers.pic_spechidden_check)),
                        ("storage", h.widget_rect(layers.pic_store_combo)),
                    ]);
                }
                crate::schema_doc::layers::LayerKind::Objects => {
                    handles.extend([
                        ("name", h.widget_rect(layers.obj_name_edit)),
                        ("stack", h.widget_rect(layers.obj_stack_check)),
                        ("requires", h.widget_rect(layers.obj_requires_combo)),
                        ("marker color", h.widget_rect(layers.obj_marker_color_btn)),
                        ("marker symbol", h.widget_rect(layers.obj_marker_glyph_btn)),
                        ("fields grid", h.widget_rect(layers.obj_fields_grid)),
                        ("add field", h.widget_rect(layers.obj_addfield_btn)),
                        ("remove field", h.widget_rect(layers.obj_removefield_btn)),
                        ("help", h.widget_rect(layers.obj_detail_help)),
                        ("advanced", h.widget_rect(layers.obj_adv_group)),
                        ("key", h.widget_rect(layers.obj_key_edit)),
                        ("storage", h.widget_rect(layers.obj_store_combo)),
                    ]);
                }
                crate::schema_doc::layers::LayerKind::TileTypes => {
                    handles.extend([
                        ("tile hint", h.widget_rect(layers.tile_hint)),
                        ("tile grid", h.widget_rect(layers.tile_grid)),
                    ]);
                }
            }
            for (name, rect) in handles {
                let rect =
                    rect.unwrap_or_else(|| panic!("{width}x{height} {label}: {name} visible"));
                assert!(
                    rect.x >= scroll_rect.x - 1
                        && rect.right() <= right_limit
                        && rect.y >= scroll_rect.y - 1,
                    "{width}x{height} {label}: {name} stays inside the page width: {rect:?} vs {scroll_rect:?}"
                );
            }
            let (up_btn, down_btn, tile_grid) = {
                let layers = schema_state(&h, &doc).layers.as_ref().unwrap();
                (layers.up_btn, layers.down_btn, layers.tile_grid)
            };
            let up_rect = h.widget_rect(up_btn).expect("Up");
            let down_rect = h.widget_rect(down_btn).expect("Down");
            let tile_symbol_w = h.ui()[tile_grid].columns()[3].width();
            let up_text = h.ui().text_size("Up", false).width;
            let down_text = h.ui().text_size("Down", false).width;
            assert!(
                up_rect.width >= up_text + 12 && down_rect.width >= down_text + 12,
                "{width}x{height} {label}: Up/Down buttons fit their captions: {up_rect:?} / {down_rect:?}"
            );
            if kind == crate::schema_doc::layers::LayerKind::TileTypes {
                assert!(
                    tile_symbol_w >= 64 + 8,
                    "{width}x{height} {label}: Symbol column leaves room for the 64px tile glyph and scrollbar: {tile_symbol_w}"
                );
            }
        }
        if width == 900 {
            send_schema(
                &mut h,
                SchemaMsg::LayerSelect {
                    doc: doc.clone(),
                    row: rows
                        .iter()
                        .position(|row| row.kind == crate::schema_doc::layers::LayerKind::Picture)
                        .unwrap(),
                },
            );
            settle(&mut h);
            save_app_screenshot(&mut h, "r12-layers-page-900x700.png");
        }
    }
}

fn add_demo_layers_through_ui(h: &mut Harness<App>, schema_doc: &DocKey) {
    tab(h, schema_doc, 1);
    let add_picture = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_picture_btn;
    h.click_widget(add_picture);
    settle(h);
    let ok = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.type_text("Aura");
    settle(h);
    h.click_widget(ok);
    settle(h);
    let add_objects = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_objects_btn;
    h.click_widget(add_objects);
    settle(h);
    let ok = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.type_text("Lights");
    settle(h);
    h.click_widget(ok);
    settle(h);
    let add_field = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .obj_addfield_btn;
    h.click_widget(add_field);
    settle(h);
    h.type_text("Radius");
    settle(h);
    let ok = schema_state(h, schema_doc)
        .add_field_dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(h);
    let add_tile = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_tile_btn;
    h.click_widget(add_tile);
    settle(h);
    let ok = schema_state(h, schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.type_text("Light Source");
    settle(h);
    h.click_widget(ok);
    settle(h);
}

#[test]
fn r12_layers_and_map_screenshots_1024_and_1600_classic_and_dark() {
    for (width, height, label) in [
        (1024, 768, "1024x768"),
        (1600, 900, "1600x900"),
        (900, 700, "900x700"),
    ] {
        let Some((mut h, _temp, _hooks, project)) =
            open_review_project(&format!("r12-shots-{label}"), width, height)
        else {
            eprintln!("skipping r12 screenshots {label}: no test data");
            continue;
        };
        let map_key = project
            .map_documents
            .iter()
            .find(|(_, map)| {
                map.graphic_layers
                    .get("ground")
                    .is_some_and(|layer| !layer.rows.is_empty())
            })
            .map(|(key, _)| key.clone())
            .or_else(|| project.map_documents.keys().next().cloned())
            .expect("a map");
        let map_doc = DocKey::Map(map_key.clone());
        h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
        settle(&mut h);
        let schema_doc = DocKey::Schema("maps".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
        settle(&mut h);
        add_demo_layers_through_ui(&mut h, &schema_doc);

        // Paint the new layer and place a light before the screenshots.
        h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
        settle(&mut h);
        send_map_edit(
            &mut h,
            &map_doc,
            crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Graphic(
                "aura".into(),
            )),
        );
        send_map_edit(
            &mut h,
            &map_doc,
            crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
        );
        click_map_tile(&mut h, &map_doc, (2, 2));
        send_map_edit(
            &mut h,
            &map_doc,
            crate::map_edit::MapEditMsg::SetActiveLayer(crate::map_edit::layers::LayerId::Entity(
                "lights".into(),
            )),
        );
        send_map_edit(
            &mut h,
            &map_doc,
            crate::map_edit::MapEditMsg::StampInt {
                layer: "lights".into(),
                path: "radius".into(),
                value: 5,
            },
        );
        send_map_edit(
            &mut h,
            &map_doc,
            crate::map_edit::MapEditMsg::SetTool(crate::map_edit::tools::Tool::Brush),
        );
        click_map_tile(&mut h, &map_doc, (3, 3));

        let dark = h
            .ui()
            .theme()
            .expect("theme")
            .schemes()
            .position(|scheme| scheme.name == "Classic Dark")
            .expect("Classic Dark");

        for scheme in ["classic", "classic-dark"] {
            if scheme == "classic-dark" {
                h.send(Msg::Work(crate::dialogs::messages::WorkMsg::TestSetScheme(
                    bevel::Theme::classic()
                        .scheme("Classic Dark")
                        .expect("Classic Dark")
                        .clone(),
                )));
                settle(&mut h);
            }
            // Layers page: picture, objects, tile types.
            h.send(Msg::Document(DocumentMsg::Activate(schema_doc.clone())));
            settle(&mut h);
            tab(&mut h, &schema_doc, 1);
            let picture_row = schema_state(&h, &schema_doc)
                .layers
                .as_ref()
                .unwrap()
                .rows
                .iter()
                .position(|row| row.key == "aura")
                .expect("aura row");
            send_schema(
                &mut h,
                SchemaMsg::LayerSelect {
                    doc: schema_doc.clone(),
                    row: picture_row,
                },
            );
            save_app_screenshot(&mut h, &format!("r12-layers-picture-{scheme}-{label}.png"));
            let objects_row = schema_state(&h, &schema_doc)
                .layers
                .as_ref()
                .unwrap()
                .rows
                .iter()
                .position(|row| row.key == "lights")
                .expect("lights row");
            send_schema(
                &mut h,
                SchemaMsg::LayerSelect {
                    doc: schema_doc.clone(),
                    row: objects_row,
                },
            );
            save_app_screenshot(&mut h, &format!("r12-layers-objects-{scheme}-{label}.png"));
            let tiles_row = schema_state(&h, &schema_doc)
                .layers
                .as_ref()
                .unwrap()
                .rows
                .iter()
                .position(|row| row.key == "specs")
                .expect("specs row");
            send_schema(
                &mut h,
                SchemaMsg::LayerSelect {
                    doc: schema_doc.clone(),
                    row: tiles_row,
                },
            );
            save_app_screenshot(
                &mut h,
                &format!("r12-layers-tile-types-{scheme}-{label}.png"),
            );
            // Enums page with the TileSpec link to Layers.
            tab(&mut h, &schema_doc, 3);
            let tile_enum_row = schema_state(&h, &schema_doc)
                .enum_names
                .iter()
                .position(|name| name == "TileSpec")
                .expect("TileSpec enum");
            send_schema(
                &mut h,
                SchemaMsg::SelectEnum {
                    doc: schema_doc.clone(),
                    row: tile_enum_row,
                },
            );
            save_app_screenshot(
                &mut h,
                &format!("r12-enums-tile-types-{scheme}-{label}.png"),
            );
            // Map editor with the placed light marker.
            h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
            settle(&mut h);
            save_app_screenshot(&mut h, &format!("r12-map-lights-{scheme}-{label}.png"));
        }
        let _ = dark;
    }
}

#[test]
fn r12_remove_builtin_layer_asks_counts_maps_and_undo_restores_data() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r12-remove", 1024, 768) else {
        eprintln!(
            "skipping r12_remove_builtin_layer_asks_counts_maps_and_undo_restores_data: no test data"
        );
        return;
    };
    let map_key = project
        .map_documents
        .iter()
        .find(|(_, map)| {
            map.entity_layers
                .get("warps")
                .is_some_and(|warps| !warps.is_empty())
        })
        .map(|(key, _)| key.clone())
        .expect("a map with warps");
    let warps_before = project.map_documents[&map_key]
        .entity_layers
        .get("warps")
        .cloned()
        .expect("warps");
    let map_doc = DocKey::Map(map_key.clone());
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    settle(&mut h);
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let warps_row = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|row| row.key == "warps")
        .expect("warps row");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: warps_row,
        },
    );
    let remove_btn = schema_state(&h, &doc).layers.as_ref().unwrap().remove_btn;
    h.click_widget(remove_btn);
    settle(&mut h);
    assert!(
        schema_state(&h, &doc).pending.is_some(),
        "removing a used layer asks first"
    );
    // The confirmation button is the dialog's default; Enter confirms it.
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        assert!(schema.entity_layer("warps").is_none());
        assert!(
            !open.project.map_documents[&map_key]
                .entity_layers
                .contains_key("warps")
        );
    }
    h.send(Msg::Document(DocumentMsg::Activate(map_doc.clone())));
    settle(&mut h);
    assert!(
        m47_v1_map_doc(&h, &map_doc).is_some(),
        "map still opens without warps"
    );
    h.send(Msg::Document(DocumentMsg::Activate(doc.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        assert!(schema.entity_layer("warps").is_some());
        assert_eq!(
            open.project.map_documents[&map_key]
                .entity_layers
                .get("warps"),
            Some(&warps_before)
        );
    }
}

#[test]
fn r12_map_layer_panel_follows_schema_and_scrolls() {
    let Some((mut h, _temp, _hooks, project)) = open_review_project("r12-map-panel", 1024, 768)
    else {
        eprintln!("skipping r12_map_layer_panel_follows_schema_and_scrolls: no test data");
        return;
    };
    let map_key = project
        .map_documents
        .iter()
        .find(|(_, map)| {
            map.graphic_layers
                .get("ground")
                .is_some_and(|layer| !layer.rows.is_empty())
        })
        .map(|(key, _)| key.clone())
        .or_else(|| project.map_documents.keys().next().cloned())
        .expect("a map");
    let map_doc = DocKey::Map(map_key.clone());
    let schema_doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(map_doc.clone())));
    settle(&mut h);
    h.send(Msg::Document(DocumentMsg::Open(schema_doc.clone())));
    settle(&mut h);
    tab(&mut h, &schema_doc, 1);
    let activate_schema = |h: &mut Harness<App>| {
        h.send(Msg::Document(DocumentMsg::Activate(schema_doc.clone())));
        settle(h);
    };
    assert_map_panel_matches_schema(&mut h, &map_doc);
    let all_labels: Vec<String> = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names()
        .into_iter()
        .map(|(_, label)| label)
        .collect();
    assert!(
        all_labels.iter().any(|label| label == "Signs"),
        "Signs is in the panel: {all_labels:?}"
    );
    assert!(
        all_labels.iter().any(|label| label == "Warps"),
        "Warps is in the panel: {all_labels:?}"
    );

    // External schema edit on disk: add a picture layer and wait for reload.
    let root = h.app().open.as_ref().unwrap().path.clone();
    let root_text = root.to_string_lossy().into_owned();
    let mut disk =
        eostudio_core::project::Project::load(&eostudio_core::project::NativeFs, &root_text)
            .expect("load project from disk");
    let mut refs = eostudio_core::index::RefIndex::build(&disk);
    let disk_layer = eostudio_core::schema_edit::default_graphic_layer(
        "disk_spark".into(),
        "Disk Spark".into(),
        "gfx003".into(),
    );
    eostudio_core::schema_edit::SchemaCommand::add_graphic_layer(
        &disk,
        disk_layer,
        Some("emf".into()),
    )
    .expect("disk layer command")
    .apply(&mut disk, &mut refs)
    .expect("apply disk layer");
    let schema_path = root.join("schema/maps.toml");
    unshare_file(&schema_path);
    fs::write(
        &schema_path,
        disk.schema_files
            .get("maps")
            .expect("schema source")
            .clone(),
    )
    .expect("write external schema");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let loaded = h
            .app()
            .open
            .as_ref()
            .and_then(|open| open.project.schema("maps"))
            .is_some_and(|schema| schema.graphic_layer("disk_spark").is_some());
        if loaded {
            break;
        }
        assert!(Instant::now() < deadline, "external schema edit reloaded");
        let _ = h.wait_for_message(Duration::from_millis(50));
        h.paint();
    }
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);
    let disk_row = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names()
        .iter()
        .position(|(id, _)| *id == crate::map_edit::layers::LayerId::Graphic("disk_spark".into()))
        .expect("disk layer row");
    click_map_panel_row(&mut h, &map_doc, disk_row);
    assert_eq!(
        m47_v1_map_doc(&h, &map_doc).unwrap().edit.active_layer,
        crate::map_edit::layers::LayerId::Graphic("disk_spark".into())
    );

    // Add a picture layer through the dialog.
    activate_schema(&mut h);
    let add_picture = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_picture_btn;
    h.click_widget(add_picture);
    settle(&mut h);
    h.type_text("Aura");
    settle(&mut h);
    let ok = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);
    let aura_row = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names()
        .iter()
        .position(|(id, _)| *id == crate::map_edit::layers::LayerId::Graphic("aura".into()))
        .expect("aura row");
    click_map_panel_row(&mut h, &map_doc, aura_row);
    assert_eq!(
        m47_v1_map_doc(&h, &map_doc).unwrap().edit.active_layer,
        crate::map_edit::layers::LayerId::Graphic("aura".into())
    );

    // Hide Ground, then rename Aura's label and key: visibility and active follow the layer.
    let (ground_row, ground_eye) = {
        let rows = m47_v1_map_doc(&h, &map_doc)
            .unwrap()
            .layers_ui
            .as_ref()
            .unwrap()
            .row_names();
        let index = rows
            .iter()
            .position(|(id, _)| *id == crate::map_edit::layers::LayerId::Graphic("ground".into()))
            .expect("ground row");
        let rect = h
            .widget_rect(
                m47_v1_map_doc(&h, &map_doc)
                    .unwrap()
                    .layers_ui
                    .as_ref()
                    .unwrap()
                    .canvas,
            )
            .unwrap();
        (
            index,
            Point::new(
                rect.x + crate::map_edit::layers::TOGGLE_X + 6,
                rect.y
                    + crate::map_edit::layers::HEADER_HEIGHT
                    + index as i32 * crate::map_edit::layers::ROW_HEIGHT
                    + crate::map_edit::layers::ROW_HEIGHT / 2,
            ),
        )
    };
    h.click(ground_eye);
    settle(&mut h);
    assert!(
        !m47_v1_map_doc(&h, &map_doc)
            .unwrap()
            .layers_ui
            .as_ref()
            .unwrap()
            .row_visible(ground_row)
    );
    let schema_row = |h: &Harness<App>, kind: crate::schema_doc::layers::LayerKind, key: &str| {
        schema_state(h, &schema_doc)
            .layers
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .position(|row| row.kind == kind && row.key == key)
            .expect("schema layer row")
    };
    let aura_schema_row = schema_row(&h, crate::schema_doc::layers::LayerKind::Picture, "aura");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: schema_doc.clone(),
            row: aura_schema_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: schema_doc.clone(),
            key: "name".into(),
            value: "Aura Glow".into(),
        },
    );
    assert_map_panel_matches_schema(&mut h, &map_doc);
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: schema_doc.clone(),
            key: "key".into(),
            value: "aura_glow".into(),
        },
    );
    assert_map_panel_matches_schema(&mut h, &map_doc);
    assert_eq!(
        m47_v1_map_doc(&h, &map_doc).unwrap().edit.active_layer,
        crate::map_edit::layers::LayerId::Graphic("aura_glow".into()),
        "active follows a key rename"
    );
    let ground_visible = |h: &Harness<App>| {
        let state = m47_v1_map_doc(h, &map_doc).unwrap();
        let layers = state.layers_ui.as_ref().unwrap();
        let rows = layers.row_names();
        let index = rows
            .iter()
            .position(|(id, _)| *id == crate::map_edit::layers::LayerId::Graphic("ground".into()))
            .unwrap();
        layers.row_visible(index)
    };
    assert!(!ground_visible(&h), "Ground stays hidden after rename");

    // Reorder the active layer; active and visibility stay with their layers.
    let aura_order = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema("maps")
        .unwrap()
        .graphic_layer("aura_glow")
        .unwrap()
        .order;
    let before_row = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .active_row_index()
        .unwrap();
    let aura_schema_row = schema_row(
        &h,
        crate::schema_doc::layers::LayerKind::Picture,
        "aura_glow",
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: schema_doc.clone(),
            row: aura_schema_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerAction {
            doc: schema_doc.clone(),
            action: crate::msg::SchemaLayerAction::Up,
        },
    );
    assert_map_panel_matches_schema(&mut h, &map_doc);
    let after_row = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .active_row_index()
        .unwrap();
    assert_eq!(before_row, after_row, "moving a layer keeps its panel row");
    assert_ne!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .graphic_layer("aura_glow")
            .unwrap()
            .order,
        aura_order,
        "the drawing order changed"
    );
    assert_eq!(
        m47_v1_map_doc(&h, &map_doc).unwrap().edit.active_layer,
        crate::map_edit::layers::LayerId::Graphic("aura_glow".into())
    );
    assert!(!ground_visible(&h), "Ground stays hidden after reorder");
    click_map_panel_row(&mut h, &map_doc, after_row);
    assert_eq!(
        m47_v1_map_doc(&h, &map_doc).unwrap().edit.active_layer,
        crate::map_edit::layers::LayerId::Graphic("aura_glow".into())
    );

    // Add, rename and remove an objects layer; undo and redo keep the panel in step.
    activate_schema(&mut h);
    let add_objects = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .add_objects_btn;
    h.click_widget(add_objects);
    settle(&mut h);
    h.type_text("Orbs");
    settle(&mut h);
    let ok = schema_state(&h, &schema_doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);
    let orbs_row = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names()
        .iter()
        .position(|(id, _)| *id == crate::map_edit::layers::LayerId::Entity("orbs".into()))
        .expect("orbs row");
    click_map_panel_row(&mut h, &map_doc, orbs_row);
    let orbs_schema_row = schema_row(&h, crate::schema_doc::layers::LayerKind::Objects, "orbs");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: schema_doc.clone(),
            row: orbs_schema_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: schema_doc.clone(),
            key: "name".into(),
            value: "Glow Orbs".into(),
        },
    );
    assert_map_panel_matches_schema(&mut h, &map_doc);
    activate_schema(&mut h);
    send_schema(
        &mut h,
        SchemaMsg::LayerAction {
            doc: schema_doc.clone(),
            action: crate::msg::SchemaLayerAction::Remove,
        },
    );
    assert!(schema_state(&h, &schema_doc).pending.is_some());
    h.press_key(InputKey::Enter, Modifiers::NONE);
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);
    assert!(
        !m47_v1_map_doc(&h, &map_doc)
            .unwrap()
            .layers_ui
            .as_ref()
            .unwrap()
            .row_names()
            .iter()
            .any(|(_, label)| label == "Glow Orbs")
    );
    h.send(Msg::Document(DocumentMsg::Activate(schema_doc.clone())));
    settle(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);
    assert!(
        m47_v1_map_doc(&h, &map_doc)
            .unwrap()
            .layers_ui
            .as_ref()
            .unwrap()
            .row_names()
            .iter()
            .any(|(_, label)| label == "Glow Orbs"),
        "undo restores the layer row"
    );
    activate_schema(&mut h);
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);
    assert!(
        !m47_v1_map_doc(&h, &map_doc)
            .unwrap()
            .layers_ui
            .as_ref()
            .unwrap()
            .row_names()
            .iter()
            .any(|(_, label)| label == "Glow Orbs"),
        "redo removes it again"
    );
    activate_schema(&mut h);
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    assert_map_panel_matches_schema(&mut h, &map_doc);

    // Ten extra layers at 1024x768: all rows present and no sideways scrolling.
    activate_schema(&mut h);
    for index in 0..10 {
        let add = schema_state(&h, &schema_doc)
            .layers
            .as_ref()
            .unwrap()
            .add_picture_btn;
        h.click_widget(add);
        settle(&mut h);
        h.type_text(&format!("Extra {index}"));
        settle(&mut h);
        let ok = schema_state(&h, &schema_doc)
            .layers
            .as_ref()
            .unwrap()
            .dialog
            .as_ref()
            .unwrap()
            .ok;
        h.click_widget(ok);
        settle(&mut h);
    }
    assert_map_panel_matches_schema(&mut h, &map_doc);
    let rows = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names();
    for index in 0..10 {
        assert!(
            rows.iter()
                .any(|(_, label)| label == &format!("Extra {index}")),
            "Extra {index} is in the panel"
        );
    }
    let scroll = m47_v1_map_doc(&h, &map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .scroll;
    assert!(
        !h.ui()[scroll].scroll_bars().1,
        "no horizontal layer scrollbar"
    );

    // A short window scrolls vertically, and a row below the fold is still clickable.
    let Some((mut short, _short_temp, _short_hooks, short_project)) =
        open_review_project("r12-map-panel-short", 1024, 480)
    else {
        return;
    };
    let short_map_key = short_project
        .map_documents
        .keys()
        .next()
        .cloned()
        .expect("a map");
    let short_map_doc = DocKey::Map(short_map_key);
    let short_schema_doc = DocKey::Schema("maps".to_owned());
    short.send(Msg::Document(DocumentMsg::Open(short_map_doc.clone())));
    settle(&mut short);
    short.send(Msg::Document(DocumentMsg::Open(short_schema_doc.clone())));
    settle(&mut short);
    tab(&mut short, &short_schema_doc, 1);
    for index in 0..10 {
        let add = schema_state(&short, &short_schema_doc)
            .layers
            .as_ref()
            .unwrap()
            .add_picture_btn;
        short.click_widget(add);
        settle(&mut short);
        short.type_text(&format!("Extra {index}"));
        settle(&mut short);
        let ok = schema_state(&short, &short_schema_doc)
            .layers
            .as_ref()
            .unwrap()
            .dialog
            .as_ref()
            .unwrap()
            .ok;
        short.click_widget(ok);
        settle(&mut short);
    }
    assert_map_panel_matches_schema(&mut short, &short_map_doc);
    let short_scroll = m47_v1_map_doc(&short, &short_map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .scroll;
    assert!(
        short.ui()[short_scroll].scroll_bars().0,
        "the tall layer list gets a vertical scrollbar in a short window"
    );
    assert!(
        !short.ui()[short_scroll].scroll_bars().1,
        "still no sideways scrollbar"
    );
    let last_row = m47_v1_map_doc(&short, &short_map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names()
        .len()
        - 1;
    click_map_panel_row(&mut short, &short_map_doc, last_row);
    let last_id = m47_v1_map_doc(&short, &short_map_doc)
        .unwrap()
        .layers_ui
        .as_ref()
        .unwrap()
        .row_names()[last_row]
        .0
        .clone();
    assert_eq!(
        m47_v1_map_doc(&short, &short_map_doc)
            .unwrap()
            .edit
            .active_layer,
        last_id
    );
    assert!(
        short.ui()[short_scroll].scroll_position().y > 0,
        "clicking a low row scrolls it into view"
    );
}

#[test]
fn r12_layers_page_selected_row_and_keyboard_moves() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-selected-row", 1024, 768)
    else {
        eprintln!("skipping r12_layers_page_selected_row_and_keyboard_moves: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let (list, add_picture, first_key, second_key) = {
        let state = schema_state(&h, &doc);
        let layers = state.layers.as_ref().expect("layers page");
        assert_eq!(layers.selected, layers.rows.first().cloned());
        (
            layers.list,
            state.add_field_btn,
            layers.rows[0].clone(),
            layers.rows[1].clone(),
        )
    };
    assert_eq!(
        h.ui()[list].selection(),
        Some(((0, 0), (0, 0))),
        "opening the page selects the first layer"
    );
    // The selection stays visible even when the page focus moves elsewhere.
    h.focus_widget(add_picture);
    settle(&mut h);
    assert_eq!(
        h.ui()[list].selection(),
        Some(((0, 0), (0, 0))),
        "selection stays on the selected row without focus"
    );

    // Keyboard Up/Down moves the selected layer.
    h.focus_widget(list);
    h.press_key(InputKey::Down, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .selected
            .clone(),
        Some(second_key.clone())
    );
    h.press_key(InputKey::Up, Modifiers::NONE);
    settle(&mut h);
    assert_eq!(
        schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .selected
            .clone(),
        Some(first_key.clone())
    );

    // Adding selects the new layer row; moving and undo/redo keep its row selected.
    let add_picture = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .add_picture_btn;
    h.click_widget(add_picture);
    settle(&mut h);
    h.type_text("Aura");
    settle(&mut h);
    let ok = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(&mut h);
    let selected_row = |h: &Harness<App>| {
        let state = schema_state(h, &doc);
        let layers = state.layers.as_ref().unwrap();
        let selected = layers.selected.as_ref().expect("selected layer");
        let row = layers
            .rows
            .iter()
            .position(|candidate| candidate == selected)
            .expect("selected row");
        (selected.clone(), row, layers.list)
    };
    let (selected, row, list) = selected_row(&h);
    assert_eq!(selected.kind, crate::schema_doc::layers::LayerKind::Picture);
    assert_eq!(selected.key, "aura");
    assert_eq!(h.ui()[list].selection(), Some(((row, 0), (row, 0))));
    send_schema(
        &mut h,
        SchemaMsg::LayerAction {
            doc: doc.clone(),
            action: crate::msg::SchemaLayerAction::Up,
        },
    );
    let (moved, moved_row, list) = selected_row(&h);
    assert_eq!(moved.key, "aura");
    assert_ne!(moved_row, row);
    assert_eq!(
        h.ui()[list].selection(),
        Some(((moved_row, 0), (moved_row, 0)))
    );
    h.send(Msg::Menu(MenuMsg::Undo));
    settle(&mut h);
    let (undone, undone_row, list) = selected_row(&h);
    assert_eq!(undone.key, "aura");
    assert_ne!(undone_row, moved_row);
    assert_eq!(
        h.ui()[list].selection(),
        Some(((undone_row, 0), (undone_row, 0)))
    );
    h.send(Msg::Menu(MenuMsg::Redo));
    settle(&mut h);
    let (redone, redone_row, list) = selected_row(&h);
    assert_eq!(redone.key, "aura");
    assert_eq!(redone_row, moved_row);
    assert_eq!(
        h.ui()[list].selection(),
        Some(((redone_row, 0), (redone_row, 0)))
    );
}

#[test]
fn r12_layer_colors_use_swatches_and_the_color_dialog() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-colors", 1024, 768)
    else {
        eprintln!("skipping r12_layer_colors_use_swatches_and_the_color_dialog: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let pick_dialog = |h: &mut Harness<App>, color: bevel::Color| {
        let handle = h
            .widgets::<bevel::ColorDialog<Msg>>()
            .into_iter()
            .rev()
            .find(|handle| h.widget_rect(*handle).is_some())
            .expect("color dialog is open");
        h.ui()[handle].set_color(color);
        h.press_key(InputKey::Char('o'), Modifiers::ALT);
        h.press_key(InputKey::Enter, Modifiers::NONE);
        settle(h);
    };

    // Object marker color button opens the color dialog and stores the picked color.
    let objects_row = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|row| row.kind == crate::schema_doc::layers::LayerKind::Objects)
        .expect("objects layer row");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: objects_row,
        },
    );
    let marker_btn = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .obj_marker_color_btn;
    assert!(h.widget_rect(marker_btn).is_some());
    h.click_widget(marker_btn);
    settle(&mut h);
    assert!(
        h.widgets::<bevel::ColorDialog<Msg>>()
            .into_iter()
            .any(|handle| h.widget_rect(handle).is_some()),
        "marker color opens the color dialog"
    );
    pick_dialog(&mut h, bevel::Color::new(0xff, 0x88, 0x00, 255));
    {
        let open = h.app().open.as_ref().unwrap();
        let key = schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .selected
            .as_ref()
            .unwrap()
            .key
            .clone();
        let color = open
            .project
            .schema("maps")
            .unwrap()
            .entity_layer(&key)
            .unwrap()
            .marker_color
            .as_deref();
        assert_eq!(color, Some("#ff8800"));
    }

    // Add Tile Type has a color swatch button too.
    let add_tile = schema_state(&h, &doc).layers.as_ref().unwrap().add_tile_btn;
    h.click_widget(add_tile);
    settle(&mut h);
    let dialog_color = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .color_btn
        .expect("tile color swatch");
    h.click_widget(dialog_color);
    settle(&mut h);
    assert!(
        h.widgets::<bevel::ColorDialog<Msg>>()
            .into_iter()
            .any(|handle| h.widget_rect(handle).is_some()),
        "tile dialog color opens the color dialog"
    );
    pick_dialog(&mut h, bevel::Color::new(0x12, 0x34, 0x56, 255));
    let name_edit = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .name_edit;
    h.focus_widget(name_edit);
    h.type_text("Aura Lamp");
    settle(&mut h);
    let ok = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .enum_attr_str("TileSpec", "aura_lamp", "color"),
        Some("#123456")
    );

    // The tile table shows a swatch in Color; picking it opens the dialog and updates it.
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: objects_row + 1,
        },
    );
    let (tile_grid, tile_row) = {
        let state = schema_state(&h, &doc);
        let layers = state.layers.as_ref().unwrap();
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let grid = schema.map.as_ref().unwrap().grid_layers.first().unwrap();
        let row = schema
            .enum_def(&grid.enum_name)
            .unwrap()
            .values
            .keys()
            .position(|variant| variant == "aura_lamp")
            .expect("new tile type row");
        (layers.tile_grid, row)
    };
    assert!(
        h.ui()[tile_grid].cell_image(tile_row, 2).is_some(),
        "Color column draws a swatch image"
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerTileSelect {
            doc: doc.clone(),
            row: tile_row,
            col: 2,
        },
    );
    assert!(
        h.widgets::<bevel::ColorDialog<Msg>>()
            .into_iter()
            .any(|handle| h.widget_rect(handle).is_some()),
        "clicking the Color cell opens the color dialog"
    );
    pick_dialog(&mut h, bevel::Color::new(0xab, 0xcd, 0xef, 255));
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .enum_attr_str("TileSpec", "aura_lamp", "color"),
        Some("#abcdef")
    );
}

#[test]
fn r12_symbol_picker_has_builtins_and_letter_for_objects_and_tiles() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-symbols", 1024, 768)
    else {
        eprintln!(
            "skipping r12_symbol_picker_has_builtins_and_letter_for_objects_and_tiles: no test data"
        );
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let builtin = eostudio_render::map::BUILTIN_SYMBOLS;
    let letter_row = builtin.len();

    // Objects: choose a built-in symbol picture, then choose Letter.
    let objects_row = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|row| row.kind == crate::schema_doc::layers::LayerKind::Objects)
        .expect("objects layer");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: objects_row,
        },
    );
    let objects_key = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .selected
        .as_ref()
        .unwrap()
        .key
        .clone();
    let marker_symbol = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .obj_marker_glyph_btn;
    h.click_widget(marker_symbol);
    settle(&mut h);
    let list = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .symbol_dialog
        .as_ref()
        .expect("symbol picker")
        .list;
    let images = h.ui()[list].images().expect("pictures of symbols").len();
    assert_eq!(images, builtin.len() + 1, "built-in symbols plus Letter");
    let chest = builtin
        .iter()
        .position(|(key, _)| *key == "chest")
        .expect("chest symbol");
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolSelect {
            doc: doc.clone(),
            row: Some(chest),
        },
    );
    assert_eq!(
        h.ui()[list].selected(),
        Some(chest),
        "picker selects the chosen row"
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolResult {
            doc: doc.clone(),
            result: bevel::ModalResult::Ok,
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .entity_layer(&objects_key)
            .unwrap()
            .marker_glyph
            .as_deref(),
        Some("chest")
    );
    assert!(
        crate::bitmap_source::entity_marker_image("#e0a030", "chest").is_some(),
        "built-in symbol has a marker picture"
    );

    // Letter choice takes one typed letter.
    let marker_symbol = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .obj_marker_glyph_btn;
    h.click_widget(marker_symbol);
    settle(&mut h);
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolSelect {
            doc: doc.clone(),
            row: Some(letter_row),
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolLetter {
            doc: doc.clone(),
            text: "Q".into(),
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolResult {
            doc: doc.clone(),
            result: bevel::ModalResult::Ok,
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .entity_layer(&objects_key)
            .unwrap()
            .marker_glyph
            .as_deref(),
        Some("Q")
    );

    // Add Tile Type uses the same picture picker.
    let add_tile = schema_state(&h, &doc).layers.as_ref().unwrap().add_tile_btn;
    h.click_widget(add_tile);
    settle(&mut h);
    let symbol_btn = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .symbol_btn
        .expect("tile symbol button");
    h.click_widget(symbol_btn);
    settle(&mut h);
    assert!(
        schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .symbol_dialog
            .is_some(),
        "tile dialog opens the symbol picker"
    );
    let board = builtin
        .iter()
        .position(|(key, _)| *key == "board1")
        .expect("board1 symbol");
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolSelect {
            doc: doc.clone(),
            row: Some(board),
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolResult {
            doc: doc.clone(),
            result: bevel::ModalResult::Ok,
        },
    );
    assert_eq!(
        schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .dialog
            .as_ref()
            .unwrap()
            .symbol,
        "board1"
    );
    let name_edit = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .name_edit;
    h.focus_widget(name_edit);
    h.type_text("Board Light");
    settle(&mut h);
    let ok = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .dialog
        .as_ref()
        .unwrap()
        .ok;
    h.click_widget(ok);
    settle(&mut h);
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .enum_attr_str("TileSpec", "board_light", "glyph"),
        Some("board1")
    );

    // The Tile Types table draws the map's symbol picture, not its name, and the cell opens the picker.
    let tile_row = {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let grid = schema.map.as_ref().unwrap().grid_layers.first().unwrap();
        schema
            .enum_def(&grid.enum_name)
            .unwrap()
            .values
            .keys()
            .position(|key| key == "board_light")
            .expect("board_light row")
    };
    let tile_grid = schema_state(&h, &doc).layers.as_ref().unwrap().tile_grid;
    let image = h.ui()[tile_grid]
        .cell_image(tile_row, 3)
        .expect("Symbol column draws a picture");
    assert_eq!((image.width(), image.height()), (64, 32));
    send_schema(
        &mut h,
        SchemaMsg::LayerTileSelect {
            doc: doc.clone(),
            row: tile_row,
            col: 3,
        },
    );
    assert!(
        schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .symbol_dialog
            .is_some(),
        "clicking the Symbol cell opens the picker"
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolSelect {
            doc: doc.clone(),
            row: Some(chest),
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSymbolResult {
            doc: doc.clone(),
            result: bevel::ModalResult::Ok,
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .enum_attr_str("TileSpec", "board_light", "glyph"),
        Some("chest")
    );
}

#[test]
fn r12_layer_opacity_shows_percent_and_keeps_stored_values() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-opacity", 1024, 768)
    else {
        eprintln!("skipping r12_layer_opacity_shows_percent_and_keeps_stored_values: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let shadow_row = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|row| row.key == "shadow")
        .expect("shadow layer row");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: shadow_row,
        },
    );
    let opacity_spin = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .pic_opacity_spin;
    let source_before = h
        .app()
        .open
        .as_ref()
        .unwrap()
        .project
        .schema_files
        .get("maps")
        .expect("schema source")
        .clone();
    {
        let open = h.app().open.as_ref().unwrap();
        let shadow = open
            .project
            .schema("maps")
            .unwrap()
            .graphic_layer("shadow")
            .unwrap();
        assert_eq!(shadow.blend_alpha, 48);
        assert_eq!(h.ui()[opacity_spin].value(), 19, "stored 48 shows 19%");
    }
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema_files
            .get("maps")
            .unwrap(),
        &source_before,
        "merely opening the page does not rewrite the schema bytes"
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: "name".into(),
            value: "Shadow Layer".into(),
        },
    );
    assert_eq!(
        h.app()
            .open
            .as_ref()
            .unwrap()
            .project
            .schema("maps")
            .unwrap()
            .graphic_layer("shadow")
            .unwrap()
            .blend_alpha,
        48,
        "editing another setting keeps the stored blend value"
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: "opacity".into(),
            value: "100".into(),
        },
    );
    let shown = h.ui()[opacity_spin].value();
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        assert_eq!(schema.graphic_layer("shadow").unwrap().blend_alpha, 0);
        assert_eq!(shown, 100);
        assert!(
            !schema.to_toml().contains("blend_alpha"),
            "100% is stored as the default 0 (no blending)"
        );
    }
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: "opacity".into(),
            value: "50".into(),
        },
    );
    let shown = h.ui()[opacity_spin].value();
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        assert_eq!(schema.graphic_layer("shadow").unwrap().blend_alpha, 128);
        assert_eq!(shown, 50);
    }
}

#[test]
fn r12_layer_words_help_and_palette_icon_picker() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-words-icon", 1024, 768)
    else {
        eprintln!("skipping r12_layer_words_help_and_palette_icon_picker: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let objects_row = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .position(|row| row.kind == crate::schema_doc::layers::LayerKind::Picture)
        .expect("picture layer");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: objects_row,
        },
    );
    let (
        pass_label,
        align_label,
        resoff_label,
        celloff_label,
        order_label,
        thresh_label,
        frames_label,
        fill_label,
    ) = {
        let layers = schema_state(&h, &doc).layers.as_ref().unwrap();
        (
            layers.pic_pass_label,
            layers.pic_align_label,
            layers.pic_resoff_label,
            layers.pic_celloff_label,
            layers.pic_order_label,
            layers.pic_thresh_label,
            layers.pic_frames_label,
            layers.pic_fill_label,
        )
    };
    assert_eq!(h.ui()[pass_label].caption(), "Drawn:");
    assert_eq!(h.ui()[align_label].caption(), "Position on tile:");
    let resoff_hint = h.ui()[resoff_label].hint().to_owned();
    let celloff_hint = h.ui()[celloff_label].hint().to_owned();
    let order_hint = h.ui()[order_label].hint().to_owned();
    let thresh_hint = h.ui()[thresh_label].hint().to_owned();
    let frames_hint = h.ui()[frames_label].hint().to_owned();
    let fill_hint = h.ui()[fill_label].hint().to_owned();
    let hints = [
        ("Graphic offset", resoff_hint),
        ("Row offset", celloff_hint),
        ("Order in pass", order_hint),
        ("Frame width", thresh_hint),
        ("Frames", frames_hint),
        ("Fill field", fill_hint),
    ];
    for (name, hint) in &hints {
        assert!(!hint.is_empty(), "{name} has a one-line help tooltip");
        assert!(
            hint.chars().count() <= 80 && !hint.contains('\n'),
            "{name} hint is one line of at most 80 characters: {hint:?}"
        );
    }
    assert!(
        hints[0].1.contains("stored tile"),
        "Graphic offset help matches the renderer's stored-value offset"
    );

    // Palette icon uses the graphic picker, and Clear removes it.
    let icon_btn = schema_state(&h, &doc).layers.as_ref().unwrap().pic_icon_btn;
    let clear_btn = schema_state(&h, &doc)
        .layers
        .as_ref()
        .unwrap()
        .pic_icon_clear_btn;
    assert!(h.ui()[clear_btn].is_enabled());
    h.click_widget(clear_btn);
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let layer = schema
            .graphic_layer(
                &schema_state(&h, &doc)
                    .layers
                    .as_ref()
                    .unwrap()
                    .selected
                    .as_ref()
                    .unwrap()
                    .key,
            )
            .unwrap();
        assert_eq!(layer.icon, None);
    }
    assert!(!h.ui()[clear_btn].is_enabled());
    h.click_widget(icon_btn);
    settle(&mut h);
    assert!(
        h.app().gfx_picker.is_some(),
        "palette icon button opens the graphic picker"
    );
    h.send(Msg::Gfx(crate::msg::GfxMsg::PickerSelect(0)));
    h.send(Msg::Gfx(crate::msg::GfxMsg::PickerResult(
        bevel::ModalResult::Ok,
    )));
    settle(&mut h);
    {
        let open = h.app().open.as_ref().unwrap();
        let schema = open.project.schema("maps").unwrap();
        let key = schema_state(&h, &doc)
            .layers
            .as_ref()
            .unwrap()
            .selected
            .as_ref()
            .unwrap()
            .key
            .clone();
        let layer = schema.graphic_layer(&key).unwrap();
        let icon = layer.icon.as_deref().expect("picked palette icon");
        assert!(
            icon.starts_with(&format!("{}:", layer.gfx)),
            "icon stores the layer library and resource: {icon}"
        );
        let gfx_name = open.project.gfx_display_name(&layer.gfx);
        let raw_prefix = format!("{}:", layer.gfx);
        let caption = h.ui()[icon_btn].caption().to_owned();
        assert!(
            caption.contains(&gfx_name) && !caption.contains(&raw_prefix),
            "button shows the graphic name, not raw file:id: {caption}"
        );
    }
    assert!(h.ui()[clear_btn].is_enabled());
}

#[test]
fn r12_tile_types_have_one_add_button_and_clear_layer_actions() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-tile-actions", 1024, 768)
    else {
        eprintln!(
            "skipping r12_tile_types_have_one_add_button_and_clear_layer_actions: no test data"
        );
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    let (tile_row, picture_row, add_tile) = {
        let state = schema_state(&h, &doc);
        let layers = state.layers.as_ref().unwrap();
        let tile = layers
            .rows
            .iter()
            .position(|row| row.kind == crate::schema_doc::layers::LayerKind::TileTypes)
            .expect("tile types row");
        let picture = layers
            .rows
            .iter()
            .position(|row| row.kind == crate::schema_doc::layers::LayerKind::Picture)
            .expect("picture row");
        (tile, picture, layers.add_tile_btn)
    };
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: tile_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerTileSelect {
            doc: doc.clone(),
            row: 0,
            col: 0,
        },
    );
    let visible_add_buttons: Vec<_> = h
        .widgets::<bevel::Button<Msg>>()
        .into_iter()
        .filter(|button| {
            h.widget_rect(*button).is_some()
                && h.ui()[*button].caption().starts_with("Add Tile Type")
        })
        .collect();
    assert_eq!(
        visible_add_buttons,
        vec![add_tile],
        "only the top-left Add Tile Type remains"
    );
    {
        let layers = schema_state(&h, &doc).layers.as_ref().unwrap();
        assert_eq!(layers.selected_tile, Some(0));
        for (name, button, reason) in [
            ("Remove", layers.remove_btn, "Enums"),
            ("Up", layers.up_btn, "number"),
            ("Down", layers.down_btn, "number"),
        ] {
            assert!(
                !h.ui()[button].is_enabled(),
                "{name} is disabled for tile types"
            );
            let hint = h.ui()[button].hint().to_owned();
            assert!(
                hint.contains(reason) && hint.chars().count() <= 80,
                "{name} explains why in its tooltip: {hint:?}"
            );
        }
    }

    // Picture layers still have working Remove / Up / Down.
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: picture_row,
        },
    );
    {
        let layers = schema_state(&h, &doc).layers.as_ref().unwrap();
        for (name, button, hint) in [
            (
                "Remove",
                layers.remove_btn,
                "Remove the selected picture layer",
            ),
            ("Up", layers.up_btn, "Move the selected picture layer up"),
            (
                "Down",
                layers.down_btn,
                "Move the selected picture layer down",
            ),
        ] {
            assert!(
                h.ui()[button].is_enabled(),
                "{name} is enabled for pictures"
            );
            assert_eq!(h.ui()[button].hint(), hint);
        }
    }
}

#[test]
fn r12_enums_tile_types_link_goes_to_layers() {
    let Some((mut h, _temp, _hooks, _project)) = open_review_project("r12-enums-link", 1024, 768)
    else {
        eprintln!("skipping r12_enums_tile_types_link_goes_to_layers: no test data");
        return;
    };
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 3);
    let tile_row = schema_state(&h, &doc)
        .enum_names
        .iter()
        .position(|name| name == "TileSpec")
        .expect("TileSpec enum");
    send_schema(
        &mut h,
        SchemaMsg::SelectEnum {
            doc: doc.clone(),
            row: tile_row,
        },
    );
    let link = {
        let state = schema_state(&h, &doc);
        assert!(state.enum_tile_link_visible);
        let link = state.enum_layers_link;
        let caption = h.ui()[link].caption().to_owned();
        assert!(
            caption.contains("Layers"),
            "link explains where tile types are easier to edit: {caption:?}"
        );
        assert_eq!(
            h.ui()[link].hint(),
            "Open the Layers page to edit tile types"
        );
        assert!(h.widget_rect(link).is_some(), "link is shown for TileSpec");
        link
    };
    h.click_widget(link);
    settle(&mut h);
    {
        let state = schema_state(&h, &doc);
        assert_eq!(state.active_tab, 1, "link opens the Layers page");
        let layers = state.layers.as_ref().unwrap();
        assert_eq!(
            layers.selected.as_ref().map(|row| row.kind),
            Some(crate::schema_doc::layers::LayerKind::TileTypes),
            "link selects the tile types layer"
        );
    }

    // Other choice lists keep the Enums page unchanged and show no link.
    tab(&mut h, &doc, 3);
    let other_row = schema_state(&h, &doc)
        .enum_names
        .iter()
        .position(|name| name != "TileSpec")
        .expect("another enum");
    send_schema(
        &mut h,
        SchemaMsg::SelectEnum {
            doc: doc.clone(),
            row: other_row,
        },
    );
    let state = schema_state(&h, &doc);
    assert!(!state.enum_tile_link_visible);
    assert!(h.widget_rect(state.enum_layers_link).is_none());
}

#[test]
fn r12_maps_file_layouts_hides_file_settings_and_fits() {
    for (width, height, label) in [(1024, 768, "1024x768"), (900, 700, "900x700")] {
        let Some((mut h, _temp, _hooks, _project)) =
            open_review_project(&format!("r12-maps-layouts-{label}"), width, height)
        else {
            eprintln!("skipping r12_maps_file_layouts_hides_file_settings_and_fits: no test data");
            return;
        };
        let doc = DocKey::Schema("maps".to_owned());
        h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
        settle(&mut h);
        tab(&mut h, &doc, 4);
        settle(&mut h);
        let (
            scroll,
            scroll_rect,
            grid,
            grid_rect,
            header_grid,
            header_rect,
            hidden_labels,
            hidden_edits,
            hidden_checks,
            combo,
        ) = {
            let state = schema_state(&h, &doc);
            let scroll = state.scrolls[4];
            (
                scroll,
                h.widget_rect(scroll).expect("File Layouts scroll"),
                state.layout_grid,
                h.widget_rect(state.layout_grid).expect("layout grid"),
                state.layout_header_grid,
                h.widget_rect(state.layout_header_grid)
                    .expect("header grid"),
                vec![
                    state.layout_file_label,
                    state.layout_split_label,
                    state.layout_builds_label,
                ],
                vec![state.layout_file_edit, state.layout_split_edit],
                state.layout_builds_checks.to_vec(),
                state.layout_combo,
            )
        };
        assert!(
            !h.ui()[scroll].scroll_bars().1,
            "{label}: maps File Layouts has no sideways scrollbar"
        );
        for handle in hidden_labels {
            assert!(
                !h.ui()[handle].is_visible(),
                "{label}: maps File Layouts hides file labels"
            );
        }
        for handle in hidden_edits {
            assert!(
                !h.ui()[handle].is_visible(),
                "{label}: maps File Layouts hides file edits"
            );
        }
        for handle in hidden_checks {
            assert!(
                !h.ui()[handle].is_visible(),
                "{label}: maps File Layouts hides build checks"
            );
        }
        assert!(
            h.ui()[combo].is_visible(),
            "{label}: maps File Layouts keeps the layout picker"
        );
        for (name, rect) in [("grid", grid_rect), ("header", header_rect)] {
            assert!(
                rect.x >= scroll_rect.x - 1 && rect.right() < scroll_rect.right(),
                "{label}: {name} fits inside the page: {rect:?} vs {scroll_rect:?}"
            );
        }
        assert!(
            !h.ui()[grid].columns().is_empty() && !h.ui()[header_grid].columns().is_empty(),
            "{label}: layout grids have columns"
        );
        save_app_screenshot(&mut h, &format!("r12-maps-file-layouts-{label}.png"));
    }
}

#[test]
fn r12_odd_old_layer_and_tile_values_survive_editor_edits() {
    let source = eostudio_core::schema::presets::preset_sources("0.3.x")
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .expect("maps preset")
        .1;
    let source = source.replacen("color = \"#8a8f98\"", "color = \"#fff\"", 1);
    let source = source.replacen("glyph = \"wall\"", "glyph = \"my-wall\"", 1);
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        "[[map.graphic_layers]]\nkey = \"My Picture!\"\nlabel = \"Odd Picture\"\ngfx = \"gfx003\"\npass = \"row\"\nanchor = \"top_left\"\n\n# Grid layers: the tile-spec grid.",
        1,
    );
    let source = source.replacen(
        "[[map.entity_layers]]\nkey = \"spawns\"",
        "[[map.entity_layers]]\nkey = \"My Objects!\"\nlabel = \"Odd Objects\"\nstack = false\nrow_grouped = false\n\n[[map.entity_layers]]\nkey = \"spawns\"",
        1,
    );

    let temp = TempDir::new("r12-odd-editor");
    let project_dir = temp.path.join("project");
    fs::create_dir_all(&project_dir).expect("project dir");
    let root = project_dir.to_string_lossy().into_owned();
    let mut project = Project::from_preset("0.3.x", "Odd Editor").expect("preset");
    let schema = eostudio_core::schema::Schema::parse(
        "schema/maps.toml",
        &source,
        eostudio_core::schema::presets::TABLE_NAMES,
    )
    .expect("odd maps schema loads");
    project.set_schema("maps", schema, source.as_bytes().to_vec());
    project.ensure_schema_table("maps");
    project.save(&NativeFs, &root).expect("save project");

    let config = temp.path.join("config");
    fs::create_dir_all(&config).expect("config dir");
    let _hooks = TestHooks::set(Some(config), Some(project_dir));
    let mut h = Harness::<App>::new(1024, 768).expect("a GPU adapter");
    while h.app().open.is_none() {
        assert!(
            h.wait_for_message(std::time::Duration::from_secs(30)),
            "project load timed out"
        );
    }
    let main_form = h.app().form;
    {
        let __r = h.ui().form_rect(main_form).unwrap_or_default();
        h.ui().set_form_bounds(main_form, __r.x, __r.y, 1024, 768)
    };
    h.paint();
    h.paint();
    let doc = DocKey::Schema("maps".to_owned());
    h.send(Msg::Document(DocumentMsg::Open(doc.clone())));
    settle(&mut h);
    tab(&mut h, &doc, 1);
    settle(&mut h);

    let rows = schema_state(&h, &doc).layers.as_ref().unwrap().rows.clone();
    let picture_row = rows
        .iter()
        .position(|row| row.key == "My Picture!")
        .expect("odd picture layer row");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: picture_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: "name".into(),
            value: "Renamed Picture".into(),
        },
    );
    let objects_row = rows
        .iter()
        .position(|row| row.key == "My Objects!")
        .expect("odd objects layer row");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: objects_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerSetting {
            doc: doc.clone(),
            key: "name".into(),
            value: "Renamed Objects".into(),
        },
    );
    let tiles_row = rows
        .iter()
        .position(|row| row.kind == crate::schema_doc::layers::LayerKind::TileTypes)
        .expect("tile types row");
    send_schema(
        &mut h,
        SchemaMsg::LayerSelect {
            doc: doc.clone(),
            row: tiles_row,
        },
    );
    send_schema(
        &mut h,
        SchemaMsg::LayerTileCell {
            doc: doc.clone(),
            row: 0,
            col: 0,
            text: "Wall Renamed".into(),
        },
    );

    let saved = {
        let project = &h.app().open.as_ref().unwrap().project;
        String::from_utf8(project.schema_files["maps"].clone()).expect("schema text")
    };
    assert!(saved.contains("key = \"My Picture!\""), "{saved}");
    assert!(saved.contains("key = \"My Objects!\""), "{saved}");
    assert!(saved.contains("color = \"#fff\""), "{saved}");
    assert!(saved.contains("glyph = \"my-wall\""), "{saved}");
    assert!(saved.contains("label = \"Renamed Picture\""), "{saved}");
    assert!(saved.contains("label = \"Renamed Objects\""), "{saved}");
    assert!(saved.contains("label = \"Wall Renamed\""), "{saved}");
}
