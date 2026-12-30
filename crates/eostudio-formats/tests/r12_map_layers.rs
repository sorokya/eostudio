//! R12: extra map header fields, picture layers, object fields, tile types and
//! a layer moved to the middle of the file survive export and import.

use eostudio_core::index::RefIndex;
use eostudio_core::keys::Key;
use eostudio_core::map_model::{
    GraphicRow, GraphicTile, GridRow, GridTile, MapDocument, entity_record,
};
use eostudio_core::project::MemoryFs;
use eostudio_core::record::{Record, Value};
use eostudio_core::schema::{
    DefaultValue, EditorHints, EnumAttrValue, Field, FieldType, Role, Schema, presets,
};
use eostudio_core::schema_edit::{SchemaCommand, default_entity_layer, default_graphic_layer};
use eostudio_formats::emf::{EMF_LAYOUT, decode_map, encode_map};

fn apply(
    command: &SchemaCommand,
    project: &mut eostudio_core::project::Project,
    refs: &mut RefIndex,
) {
    command.apply(project, refs).expect("apply command");
}

fn int_field(name: &str, min: i64, max: i64, default: i64, roles: Vec<Role>) -> Field {
    Field {
        name: name.to_owned(),
        ty: FieldType::Int { min, max },
        reserved: false,
        roles,
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some(title(name)),
            ..Default::default()
        },
        default: Some(DefaultValue::Int(default)),
        span: None,
    }
}

fn title(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

fn custom_project() -> (eostudio_core::project::Project, RefIndex, Key, String) {
    let mut project =
        eostudio_core::project::Project::from_preset("0.3.x", "R12 Map Layers").expect("preset");
    let mut refs = RefIndex::build(&project);
    let schema = project.schema("maps").unwrap().clone();

    // Extra header field stored at the end of the map header.
    let weather = Field {
        name: "weather".into(),
        ty: FieldType::Int { min: 0, max: 252 },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Weather".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::Int(7)),
        span: None,
    };
    let command = SchemaCommand::add_field_with_layout(
        &project,
        "maps",
        "",
        schema.fields.len(),
        weather,
        None,
        Some("emf".into()),
    )
    .expect("add header field");
    apply(&command, &mut project, &mut refs);

    // Picture layer at the end of the file, then moved into the middle.
    let aura = default_graphic_layer("aura".into(), "Aura".into(), "gfx004".into());
    let command =
        SchemaCommand::add_graphic_layer(&project, aura, Some("emf".into())).expect("add layer");
    let before_schema = project.schema("maps").unwrap().clone();
    let before_source = project.schema_files["maps"].clone();
    apply(&command, &mut project, &mut refs);
    let schema = project.schema("maps").unwrap();
    let layout = schema.layout("emf").unwrap();
    let from = layout
        .items
        .iter()
        .position(|item| item.field.as_deref() == Some("aura"))
        .expect("aura layout item");
    assert_eq!(from, layout.items.len() - 1, "new layer at the end");
    let move_command =
        SchemaCommand::move_layout_item(&project, "maps", "emf", Vec::new(), from, 3)
            .expect("move aura layout item");
    apply(&move_command, &mut project, &mut refs);
    {
        let schema = project.schema("maps").unwrap();
        let layout = schema.layout("emf").unwrap();
        assert_eq!(layout.items[3].field.as_deref(), Some("aura"));
        assert_ne!(layout.items.last().unwrap().field.as_deref(), Some("aura"));
        // The layout still re-encodes and validates after the move.
        assert!(Schema::parse("schema/maps.toml", &schema.to_toml(), presets::TABLE_NAMES).is_ok());
    }
    let _ = (before_schema, before_source);

    // Object layer with every field type.
    let mut lights = default_entity_layer("lights".into(), "Lights".into());
    lights.stack = true;
    lights.marker_color = Some("#ffcc44".into());
    lights.marker_glyph = Some("L".into());
    lights
        .fields
        .push(int_field("radius", 0, 252, 3, Vec::new()));
    lights.fields.push(Field {
        name: "title".into(),
        ty: FieldType::String { max_length: 40 },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Title".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::String("Warm".into())),
        span: None,
    });
    lights.fields.push(Field {
        name: "active".into(),
        ty: FieldType::Bool,
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Active".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::Bool(true)),
        span: None,
    });
    lights.fields.push(Field {
        name: "kind".into(),
        ty: FieldType::Enum {
            name: "MapType".into(),
        },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Kind".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::Enum("normal".into())),
        span: None,
    });
    lights.fields.push(Field {
        name: "spot".into(),
        ty: FieldType::Struct(vec![
            int_field("dx", 0, 252, 1, Vec::new()),
            int_field("dy", 0, 252, 2, Vec::new()),
        ]),
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Spot".into()),
            ..Default::default()
        },
        default: None,
        span: None,
    });
    lights.fields.push(Field {
        name: "samples".into(),
        ty: FieldType::List {
            item: Box::new(FieldType::Int { min: 0, max: 252 }),
            min_items: 0,
            max_items: 8,
        },
        reserved: false,
        roles: Vec::new(),
        reference: None,
        element_reference: None,
        hints: EditorHints {
            label: Some("Samples".into()),
            ..Default::default()
        },
        default: Some(DefaultValue::List(vec![DefaultValue::Int(4)])),
        span: None,
    });
    let command = SchemaCommand::add_entity_layer(&project, lights, Some("emf".into()))
        .expect("add objects layer");
    apply(&command, &mut project, &mut refs);

    // New tile type in TileSpec.
    let command = SchemaCommand::add_tile_type(
        &project,
        "specs",
        "Light Source",
        "light_source",
        37,
        "#ffd070",
        "L",
        Some("gfx000:237".into()),
    )
    .expect("add tile type");
    apply(&command, &mut project, &mut refs);

    // Build a map document using all of it.
    let schema = project.schema("maps").unwrap().clone();
    let mut map = MapDocument::empty(&schema);
    map.header
        .insert("name".into(), Value::Str("Test Map".into()));
    map.header.insert("weather".into(), Value::Int(9));
    map.header.insert("width".into(), Value::Int(10));
    map.header.insert("height".into(), Value::Int(10));
    map.graphic_layers.get_mut("aura").unwrap().rows = vec![GraphicRow {
        y: 2,
        tiles: vec![GraphicTile { x: 3, graphic: 12 }],
    }];
    map.grid_layers.get_mut("specs").unwrap().rows = vec![GridRow {
        y: 4,
        tiles: vec![GridTile {
            x: 7,
            value: Value::Enum("light_source".into()),
        }],
    }];
    let mut spot = Record::new();
    spot.insert("dx".into(), Value::Int(3));
    spot.insert("dy".into(), Value::Int(5));
    let light = entity_record(
        &schema,
        "lights",
        &[
            ("x", Value::Int(6)),
            ("y", Value::Int(8)),
            ("radius", Value::Int(12)),
            ("title", Value::Str("Torch".into())),
            ("active", Value::Bool(false)),
            ("kind", Value::Enum("pk".into())),
            ("spot", Value::Struct(spot)),
            ("samples", Value::List(vec![Value::Int(2), Value::Int(9)])),
        ],
    );
    map.entity_layers.get_mut("lights").unwrap().push(light);
    let map_key = Key::new("test_map").expect("key");
    project.insert_map_document(map_key.clone(), map);
    let refs = RefIndex::build(&project);
    (project, refs, map_key, schema.to_toml())
}

fn second_project(schema_toml: &str) -> eostudio_core::project::Project {
    let mut project =
        eostudio_core::project::Project::from_preset("0.3.x", "Second Project").expect("preset");
    let schema = Schema::parse("schema/maps.toml", schema_toml, presets::TABLE_NAMES)
        .expect("custom map schema parses");
    project.schemas.insert("maps".to_owned(), schema);
    project
        .schema_files
        .insert("maps".to_owned(), schema_toml.as_bytes().to_vec());
    project
}

fn assert_map_data(map: &MapDocument, schema: &Schema) {
    assert_eq!(map.header.get("name"), Some(&Value::Str("Test Map".into())));
    assert_eq!(map.header.get("weather"), Some(&Value::Int(9)));
    let aura = map.graphic_layers.get("aura").expect("aura layer");
    assert_eq!(aura.rows[0].y, 2);
    assert_eq!(aura.rows[0].tiles[0].x, 3);
    assert_eq!(aura.rows[0].tiles[0].graphic, 12);
    let spec = map
        .grid_layers
        .get("specs")
        .and_then(|grid| grid.rows.first())
        .and_then(|row| row.tiles.first())
        .expect("spec tile");
    assert_eq!(spec.value, Value::Enum("light_source".into()));
    let layer = schema.entity_layer("lights").expect("lights layer");
    assert_eq!(layer.marker_color.as_deref(), Some("#ffcc44"));
    assert_eq!(layer.marker_glyph.as_deref(), Some("L"));
    let record = &map.entity_layers.get("lights").expect("lights records")[0];
    assert_eq!(record.get("x"), Some(&Value::Int(6)));
    assert_eq!(record.get("y"), Some(&Value::Int(8)));
    assert_eq!(record.get("radius"), Some(&Value::Int(12)));
    assert_eq!(record.get("title"), Some(&Value::Str("Torch".into())));
    assert_eq!(record.get("active"), Some(&Value::Bool(false)));
    assert_eq!(record.get("kind"), Some(&Value::Enum("pk".into())));
    let Some(Value::Struct(spot)) = record.get("spot") else {
        panic!("spot struct");
    };
    assert_eq!(spot.get("dx"), Some(&Value::Int(3)));
    assert_eq!(spot.get("dy"), Some(&Value::Int(5)));
    assert_eq!(
        record.get("samples"),
        Some(&Value::List(vec![Value::Int(2), Value::Int(9)]))
    );
}

#[test]
fn r12_roundtrip_extra_header_picture_objects_all_types_tile_type_and_moved_layer() {
    let (mut project, _refs, map_key, schema_toml) = custom_project();

    // EMF encode/decode keeps everything, including the moved layout item.
    {
        let schema = project.schema("maps").unwrap().clone();
        let map = project.map_documents[&map_key].clone();
        let raw = map.refs_to_ids(&schema, &|_, _| Some(1)).expect("refs");
        let bytes = encode_map(&schema, EMF_LAYOUT, "maps/00001.emf", &raw).expect("encode emf");
        let decoded =
            decode_map(&schema, EMF_LAYOUT, "maps/00001.emf", &bytes).expect("decode emf");
        assert_map_data(&decoded, &schema);
    }

    // Vanilla export -> import into a second project.
    let vanilla_files = eostudio_formats::vanilla::export(&mut project).expect("vanilla export");
    let map_path = vanilla_files
        .iter()
        .find(|file| file.path.starts_with("maps/") && file.path.ends_with(".emf"))
        .expect("exported map")
        .clone();
    {
        let mut second = second_project(&schema_toml);
        eostudio_formats::vanilla::import(std::slice::from_ref(&map_path), &mut second)
            .expect("vanilla import");
        let schema = second.schema("maps").unwrap().clone();
        let (_, map) = second.map_documents.iter().next().expect("imported map");
        assert_map_data(map, &schema);
        // The canonical TOML form round-trips too.
        let toml_text = map.to_toml(&schema);
        let reparsed = MapDocument::from_toml(&schema, &toml_text).expect("map toml loads");
        assert_map_data(&reparsed, &schema);
    }

    // EOSERV export -> import.
    let eoserv = eostudio_formats::eoserv::export(&mut project).expect("eoserv export");
    let eoserv_map = eoserv
        .files
        .iter()
        .find(|file| file.path.starts_with("maps/"))
        .cloned()
        .expect("eoserv map");
    {
        let mut second = second_project(&schema_toml);
        eostudio_formats::eoserv::import(&[eoserv_map], &mut second).expect("eoserv import");
        let schema = second.schema("maps").unwrap().clone();
        let (_, map) = second
            .map_documents
            .iter()
            .next()
            .expect("eoserv imported map");
        assert_map_data(map, &schema);
    }

    // Deep export -> import.
    let deep = eostudio_formats::deep::export(&mut project).expect("deep export");
    let deep_map = deep
        .files
        .iter()
        .find(|file| file.path.starts_with("maps/"))
        .cloned()
        .expect("deep map");
    {
        let mut second = second_project(&schema_toml);
        eostudio_formats::deep::import(&[deep_map], &mut second).expect("deep import");
        let schema = second.schema("maps").unwrap().clone();
        let (_, map) = second
            .map_documents
            .iter()
            .next()
            .expect("deep imported map");
        assert_map_data(map, &schema);
    }

    // A client build also accepts the project with the custom map schema.
    let fs = MemoryFs::new();
    let mut target =
        eostudio_core::project::Target::default_for(eostudio_core::project::TargetFormat::Client);
    target.output = "build/client".into();
    let options = eostudio_formats::build::BuildOptions {
        fs: &fs,
        project_root: "proj",
        allow_errors: true,
        renumber: false,
    };
    eostudio_formats::build::run_export(&mut project, &target, &options)
        .expect("client export with custom map schema");
}

#[test]
fn r12_unstored_layer_and_field_are_named_in_the_loss_report() {
    let (mut project, mut refs, _, _) = custom_project();
    let mut layer = project
        .schema("maps")
        .unwrap()
        .graphic_layer("aura")
        .unwrap()
        .clone();
    layer.label = "Aura".into();
    let command = SchemaCommand::update_graphic_layer(&project, "aura", layer, Some(None))
        .expect("unstore layer");
    apply(&command, &mut project, &mut refs);
    let command = SchemaCommand::set_entity_field_layout(&project, "lights", "title", None)
        .expect("unstore field");
    apply(&command, &mut project, &mut refs);

    let fs = MemoryFs::new();
    let mut target =
        eostudio_core::project::Target::default_for(eostudio_core::project::TargetFormat::Vanilla);
    target.output = "build/vanilla".into();
    let options = eostudio_formats::build::BuildOptions {
        fs: &fs,
        project_root: "proj",
        allow_errors: true,
        renumber: false,
    };
    let result = eostudio_formats::build::run_export(&mut project, &target, &options)
        .expect("vanilla build");
    let codes: Vec<(String, String)> = result
        .losses
        .issues
        .iter()
        .map(|issue| (issue.code.clone(), issue.detail.clone()))
        .collect();
    assert!(
        codes
            .iter()
            .any(|(code, detail)| code == "map-layer-not-exported" && detail.contains("Aura")),
        "{codes:?}"
    );
    assert!(
        codes
            .iter()
            .any(|(code, detail)| code == "map-field-not-exported" && detail.contains("Title")),
        "{codes:?}"
    );
}

#[test]
fn r12_unstored_map_losses_appear_once_in_every_export_and_only_with_maps() {
    let (mut project, mut refs, _, _) = custom_project();
    let mut layer = project
        .schema("maps")
        .unwrap()
        .graphic_layer("aura")
        .unwrap()
        .clone();
    layer.label = "Aura".into();
    let command = SchemaCommand::update_graphic_layer(&project, "aura", layer, Some(None))
        .expect("unstore layer");
    apply(&command, &mut project, &mut refs);
    let command = SchemaCommand::set_entity_field_layout(&project, "lights", "title", None)
        .expect("unstore field");
    apply(&command, &mut project, &mut refs);

    let count = |report: &eostudio_formats::loss::LossReport| {
        let layer = report
            .issues
            .iter()
            .filter(|issue| issue.code == "map-layer-not-exported")
            .count();
        let field = report
            .issues
            .iter()
            .filter(|issue| issue.code == "map-field-not-exported")
            .count();
        (layer, field)
    };

    let vanilla =
        eostudio_formats::vanilla::export_with_losses(&mut project).expect("vanilla export");
    assert_eq!(count(&vanilla.losses), (1, 1), "vanilla export losses");

    let eoserv = eostudio_formats::eoserv::export(&mut project).expect("eoserv export");
    assert_eq!(count(&eoserv.losses), (1, 1), "eoserv export losses");

    let deep = eostudio_formats::deep::export(&mut project).expect("deep export");
    assert_eq!(count(&deep.losses), (1, 1), "deep export losses");

    for format in [
        eostudio_core::project::TargetFormat::Vanilla,
        eostudio_core::project::TargetFormat::Client,
        eostudio_core::project::TargetFormat::Eoserv,
        eostudio_core::project::TargetFormat::Deep,
    ] {
        let fs = MemoryFs::new();
        let mut target = eostudio_core::project::Target::default_for(format);
        target.output = format!("build/{}", format.as_str());
        let options = eostudio_formats::build::BuildOptions {
            fs: &fs,
            project_root: "proj",
            allow_errors: true,
            renumber: false,
        };
        let result = eostudio_formats::build::run_export(&mut project, &target, &options)
            .expect("build export");
        assert_eq!(
            count(&result.losses),
            (1, 1),
            "{} build losses",
            format.as_str()
        );
    }

    // No map documents means the Not exported settings drop no data.
    project.map_documents.clear();
    let vanilla = eostudio_formats::vanilla::export_with_losses(&mut project)
        .expect("vanilla export without maps");
    assert_eq!(count(&vanilla.losses), (0, 0));
    let eoserv =
        eostudio_formats::eoserv::export(&mut project).expect("eoserv export without maps");
    assert_eq!(count(&eoserv.losses), (0, 0));
    let deep = eostudio_formats::deep::export(&mut project).expect("deep export without maps");
    assert_eq!(count(&deep.losses), (0, 0));
}

fn odd_or_normal_maps_source(odd: bool) -> String {
    let source = presets::preset_sources("0.3.x")
        .into_iter()
        .find(|(table, _)| *table == "maps")
        .expect("maps preset")
        .1;
    let (color, glyph) = if odd {
        ("#fff", "my-wall")
    } else {
        ("#8a8f98", "wall")
    };
    let source = source.replacen("color = \"#8a8f98\"", &format!("color = \"{color}\""), 1);
    let source = source.replacen("glyph = \"wall\"", &format!("glyph = \"{glyph}\""), 1);
    let (music_color, music_glyph) = if odd {
        ("gray", "")
    } else {
        ("#8a8f98", "wall")
    };
    let source = source.replacen(
        "[enum_attrs.MusicControl.finish_play_repeat]\nlabel = \"Finish, Repeat\"",
        &format!(
            "[enum_attrs.MusicControl.finish_play_repeat]\nlabel = \"Finish, Repeat\"\ncolor = \"{music_color}\"\nglyph = \"{music_glyph}\""
        ),
        1,
    );
    let (picture_key, grid_key, objects_key) = if odd {
        ("My Picture!", "My Grid!", "My Objects!")
    } else {
        ("odd_picture", "odd_grid", "odd_objects")
    };
    let source = source.replacen(
        "# Grid layers: the tile-spec grid.",
        &format!(
            "[[map.graphic_layers]]\nkey = \"{picture_key}\"\nlabel = \"Odd Picture\"\ngfx = \"gfx003\"\npass = \"row\"\nanchor = \"top_left\"\n\n# Grid layers: the tile-spec grid."
        ),
        1,
    );
    let source = source.replacen(
        "[[map.grid_layers]]\nkey = \"specs\"",
        &format!(
            "[[map.grid_layers]]\nkey = \"{grid_key}\"\nlabel = \"Odd Grid\"\nenum = \"TileSpec\"\nfield = \"odd_tile_spec\"\n\n[[map.grid_layers]]\nkey = \"specs\""
        ),
        1,
    );
    source.replacen(
        "[[map.entity_layers]]\nkey = \"spawns\"",
        &format!(
            "[[map.entity_layers]]\nkey = \"{objects_key}\"\nlabel = \"Odd Objects\"\nstack = false\nrow_grouped = false\n\n[[map.entity_layers]]\nkey = \"spawns\""
        ),
        1,
    )
}

fn project_with_maps_source(source: &str) -> eostudio_core::project::Project {
    let mut project =
        eostudio_core::project::Project::from_preset("0.3.x", "Odd Maps").expect("preset");
    let schema = Schema::parse("schema/maps.toml", source, presets::TABLE_NAMES)
        .expect("odd maps schema loads");
    project.schemas.insert("maps".to_owned(), schema.clone());
    project
        .schema_files
        .insert("maps".to_owned(), source.as_bytes().to_vec());
    let mut map = MapDocument::empty(&schema);
    map.header
        .insert("name".into(), Value::Str("Test Map".into()));
    map.header.insert("width".into(), Value::Int(10));
    map.header.insert("height".into(), Value::Int(10));
    map.graphic_layers
        .get_mut("ground")
        .expect("ground")
        .rows
        .push(GraphicRow {
            y: 0,
            tiles: vec![GraphicTile { x: 0, graphic: 1 }],
        });
    map.grid_layers
        .get_mut("specs")
        .expect("specs")
        .rows
        .push(GridRow {
            y: 0,
            tiles: vec![GridTile {
                x: 0,
                value: Value::Enum("wall".into()),
            }],
        });
    project.insert_map_document(Key::new("test_map").unwrap(), map);
    project
}

#[test]
fn r12_odd_old_map_values_load_export_identically_and_survive_edits() {
    let odd_source = odd_or_normal_maps_source(true);
    let normal_source = odd_or_normal_maps_source(false);
    let mut odd = project_with_maps_source(&odd_source);
    let mut normal = project_with_maps_source(&normal_source);

    let odd_vanilla = eostudio_formats::vanilla::export_with_losses(&mut odd)
        .expect("odd vanilla export")
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect::<Vec<_>>();
    let normal_vanilla = eostudio_formats::vanilla::export_with_losses(&mut normal)
        .expect("normal vanilla export")
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect::<Vec<_>>();
    assert_eq!(odd_vanilla, normal_vanilla, "vanilla bytes");

    let odd_eoserv = eostudio_formats::eoserv::export(&mut odd)
        .expect("odd eoserv export")
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect::<Vec<_>>();
    let normal_eoserv = eostudio_formats::eoserv::export(&mut normal)
        .expect("normal eoserv export")
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect::<Vec<_>>();
    assert_eq!(odd_eoserv, normal_eoserv, "eoserv bytes");

    let odd_deep = eostudio_formats::deep::export(&mut odd)
        .expect("odd deep export")
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect::<Vec<_>>();
    let normal_deep = eostudio_formats::deep::export(&mut normal)
        .expect("normal deep export")
        .files
        .into_iter()
        .map(|file| (file.path, file.bytes))
        .collect::<Vec<_>>();
    assert_eq!(odd_deep, normal_deep, "deep bytes");

    // Editing another field keeps every odd old value unchanged in the file.
    let mut refs = RefIndex::build(&odd);
    let mut layer = odd
        .schema("maps")
        .unwrap()
        .graphic_layer("My Picture!")
        .unwrap()
        .clone();
    layer.label = "Renamed Picture".into();
    let command = SchemaCommand::update_graphic_layer(&odd, "My Picture!", layer, None)
        .expect("edit odd-key layer");
    apply(&command, &mut odd, &mut refs);
    let command = SchemaCommand::set_enum_attr(
        &odd,
        "maps",
        "TileSpec",
        "wall",
        "label",
        Some(EnumAttrValue::String("Wall Renamed".into())),
    )
    .expect("edit odd tile type");
    apply(&command, &mut odd, &mut refs);
    let saved = std::str::from_utf8(&odd.schema_files["maps"]).expect("schema text");
    assert!(saved.contains("key = \"My Picture!\""), "{saved}");
    assert!(saved.contains("key = \"My Grid!\""), "{saved}");
    assert!(saved.contains("key = \"My Objects!\""), "{saved}");
    assert!(saved.contains("color = \"#fff\""), "{saved}");
    assert!(saved.contains("glyph = \"my-wall\""), "{saved}");
    assert!(saved.contains("color = \"gray\""), "{saved}");
    assert!(saved.contains("glyph = \"\""), "{saved}");
    assert!(saved.contains("label = \"Renamed Picture\""), "{saved}");
    assert!(saved.contains("label = \"Wall Renamed\""), "{saved}");
}
