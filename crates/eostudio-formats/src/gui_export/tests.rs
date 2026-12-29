use std::collections::BTreeMap;

use eostudio_core::gui::builtin;

use super::*;

fn builtin_json_export(previews: bool) -> RenderedGuiExport {
    let data = builtin();
    let words = BTreeMap::new();
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: previews,
        ..GuiExportOptions::default()
    };
    render_gui_export(data, &words, &SpriteImages::new(), &options).expect("built-in export")
}

#[test]
fn builtin_json_export_twice_is_identical() {
    let first = builtin_json_export(false);
    let second = builtin_json_export(false);
    assert_eq!(first.files, second.files);
    assert!(first.files.contains_key("gui.json"));
    let text = String::from_utf8(first.files["gui.json"].clone()).expect("UTF-8");
    assert!(text.starts_with('{'));
    assert!(text.ends_with("}\n"));
    assert!(!text.contains("2026"));
}

#[test]
fn json_reads_back_the_same_model() {
    for previews in [false, true] {
        let rendered = builtin_json_export(previews);
        let parsed = json::read_json(&rendered.files["gui.json"]).expect("JSON parses");
        assert_eq!(parsed, rendered.model);
        assert_eq!(parsed.screens.len(), rendered.screens);
        if previews {
            assert!(
                parsed
                    .screens
                    .values()
                    .any(|screen| !screen.previews.is_empty())
            );
        } else {
            assert!(
                parsed
                    .screens
                    .values()
                    .all(|screen| screen.previews.is_empty())
            );
        }
    }
}

fn builtin_xml_export() -> RenderedGuiExport {
    let data = builtin();
    let words = BTreeMap::new();
    let options = GuiExportOptions {
        format: GuiExportFormat::Xml,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    render_gui_export(data, &words, &SpriteImages::new(), &options).expect("built-in XML export")
}

#[test]
fn builtin_xml_export_twice_is_identical() {
    let first = builtin_xml_export();
    let second = builtin_xml_export();
    assert_eq!(first.files, second.files);
    assert!(first.files.contains_key("gui/shared.xml"));
    let screen_files = first
        .files
        .keys()
        .filter(|path| path.starts_with("gui/") && path.as_str() != "gui/shared.xml")
        .count();
    assert_eq!(screen_files, first.screens);
}

#[test]
fn xml_and_json_read_back_the_same_model() {
    let xml = builtin_xml_export();
    let xml_files: BTreeMap<String, Vec<u8>> = xml
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".xml"))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect();
    let parsed_xml = xml::read_xml(&xml_files).expect("XML parses");
    assert_eq!(parsed_xml, xml.model);
    let json = builtin_json_export(true);
    let parsed_json = json::read_json(&json.files["gui.json"]).expect("JSON parses");
    assert_eq!(parsed_xml, parsed_json);
}

#[test]
fn xml_round_trips_awkward_text_and_map_keys() {
    let data = builtin();
    let mut words = BTreeMap::new();
    for key in data.texts.keys() {
        words.insert(key.clone(), format!("<& \"quoted\" line\n{key}"));
    }
    let options = GuiExportOptions {
        format: GuiExportFormat::Xml,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let rendered =
        render_gui_export(data, &words, &SpriteImages::new(), &options).expect("XML export");
    let xml_files: BTreeMap<String, Vec<u8>> = rendered
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".xml"))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect();
    assert_eq!(
        xml::read_xml(&xml_files).expect("XML parses"),
        rendered.model
    );
}

#[test]
fn screen_sample_is_exported_with_and_without_previews() {
    for previews in [false, true] {
        let rendered = builtin_json_export(previews);
        let model = &rendered.model;
        let shop = &model.screens["shop"];
        assert_eq!(shop.sample.preview.as_deref(), Some("sample"));
        assert!(shop.sample.open.iter().any(|screen| screen == "main"));
        assert_eq!(
            shop.sample
                .values
                .get("shop.page")
                .and_then(ExportValue::text),
            Some("buy")
        );
        assert_eq!(
            shop.sample
                .values
                .get("shop.buy_count")
                .and_then(ExportValue::number),
            Some(12)
        );
        let shop_items = shop
            .sample
            .values
            .get("shop.items")
            .and_then(|value| match value {
                ExportValue::List(items) => Some(items.len()),
                _ => None,
            });
        assert!(shop_items.is_some_and(|count| count > 0));
        assert_eq!(
            shop.sample
                .values
                .get("shop.items")
                .and_then(|value| match value {
                    ExportValue::List(items) => items.first(),
                    _ => None,
                })
                .and_then(|value| match value {
                    ExportValue::Map(fields) => fields.get("item.name").and_then(ExportValue::text),
                    _ => None,
                }),
            Some("Apple")
        );
        let inventory = &model.screens["panel-inventory"];
        assert_eq!(inventory.sample.preview.as_deref(), Some("sample"));
        assert!(
            inventory.sample.values.get("inventory.items").is_some_and(
                |value| matches!(value, ExportValue::List(items) if !items.is_empty())
            )
        );
        let characters = &model.screens["character-select"];
        assert_eq!(characters.sample.preview.as_deref(), Some("sample"));
        assert_eq!(
            characters
                .sample
                .values
                .get("menu.character_3")
                .and_then(|value| match value {
                    ExportValue::Map(fields) => fields
                        .get("menu.character_3.name")
                        .and_then(ExportValue::text),
                    _ => None,
                }),
            Some("Cora")
        );
        let paperdoll = &model.screens["paperdoll"];
        assert_eq!(paperdoll.sample.preview.as_deref(), Some("own-character"));
        assert_eq!(
            paperdoll
                .sample
                .values
                .get("paperdoll.armor_graphic")
                .and_then(ExportValue::number),
            Some(65)
        );
        let main_menu = &model.screens["main-menu"];
        assert!(main_menu.sample.open.is_empty());
        assert_eq!(main_menu.sample.preview.as_deref(), Some("normal"));
        assert_eq!(
            main_menu
                .sample
                .values
                .get("menu.version_line")
                .and_then(ExportValue::text),
            Some("0.3.29V -h: 127.0.0.1")
        );
        let loading = &model.screens["menu-loading"];
        assert_eq!(
            loading.sample.open,
            vec!["character-select".to_owned(), "menu-loading".to_owned()],
            "the sample open list follows the main preview"
        );
        if previews {
            assert_eq!(shop.previews.len(), 12);
            assert_eq!(shop.previews[0].name, "menu");
            assert!(
                shop.previews
                    .iter()
                    .any(|preview| preview.main && preview.name == "sample")
            );
        } else {
            assert!(shop.previews.is_empty());
        }
    }
    let older = render_gui_export(
        eostudio_core::gui::builtin_for_preset("0.0.28"),
        &BTreeMap::new(),
        &SpriteImages::new(),
        &GuiExportOptions::default(),
    )
    .expect("0.0.28 export");
    let shop = &older.model.screens["shop"];
    assert_eq!(shop.sample.preview.as_deref(), Some("sample"));
    assert!(!shop.sample.values.is_empty());
    assert!(
        shop.sample.open.iter().any(|screen| screen == "main"),
        "the 0.0.28 shop sample uses its main preview's open list"
    );
    let old_paperdoll = &older.model.screens["paperdoll"];
    assert_eq!(
        old_paperdoll.sample.preview.as_deref(),
        Some("own-character")
    );
    assert!(
        old_paperdoll
            .sample
            .open
            .iter()
            .any(|screen| screen == "main")
    );
}

#[test]
fn export_carries_the_new_format_fields() {
    let rendered = builtin_json_export(true);
    let model = &rendered.model;
    assert_eq!(
        model.theme.edit_look["standard"].body.as_deref(),
        Some("edit.box")
    );
    assert!(model.theme.edit_look["plain"].strength.is_some());
    assert_eq!(model.theme.picture_kind["item-icon"].graphic, 23);
    assert_eq!(model.theme.picture_kind["spell-icon"].frames, 2);
    assert_eq!(model.theme.picture_kind["memo-npc"].fit, Some([200, 88]));
    assert!(model.theme.styles.values().all(|style| !style.bold));
    assert_eq!(model.theme.default_style.face, "MS Sans Serif");
    assert_eq!(model.theme.default_style.size, 8);
    assert_eq!(model.theme.default_style.color, "#000000");
    let main_menu = &model.screens["main-menu"];
    assert!(!main_menu.wheel);
    assert!(main_menu.behind.is_empty());
    assert!(main_menu.previews.iter().any(|preview| preview.main));
    let shop = &model.screens["shop"];
    assert!(shop.behind.iter().any(|key| key == "main"));
    assert_eq!(shop.sample.preview.as_deref(), Some("sample"));
    let inventory = &model.screens["panel-inventory"];
    assert!(
        inventory
            .elements
            .iter()
            .filter(|element| element.in_front)
            .count()
            == 2
    );
    let chest = &model.screens["chest"];
    assert!(
        chest
            .elements
            .iter()
            .any(|element| element.picture_kind.as_deref() == Some("item-ground"))
    );
    let create_character = &model.screens["create-character"];
    assert!(
        create_character
            .elements
            .iter()
            .any(|element| element.letter_case == Some(model::ExportTextCase::Name))
    );
    let amount = &model.screens["amount-box"];
    assert!(
        amount
            .elements
            .iter()
            .any(|element| element.look.as_deref() == Some("plain"))
    );
    let select = model.actions["menu.password-select"]
        .effects
        .iter()
        .find(|effect| matches!(effect.kind, model::ExportEffectKind::Keypad { .. }))
        .expect("keypad effect");
    assert!(matches!(
        &select.kind,
        model::ExportEffectKind::Keypad { operation, .. } if operation == "select"
    ));
    assert!(model.actions["menu.at-sign"].effects.iter().any(|effect| {
        matches!(&effect.kind, model::ExportEffectKind::Type { element, text } if element == "email" && text == "@")
    }));
    let hair = model.actions["menu.pick-hair-style"]
        .effects
        .iter()
        .find(|effect| matches!(effect.kind, model::ExportEffectKind::Set { .. }))
        .expect("set effect");
    assert!(matches!(
        &hair.kind,
        model::ExportEffectKind::Set { base, base_multiply: 8, add: 1, .. } if base.as_deref() == Some("menu.preview.hair_page")
    ));
    let json_text = String::from_utf8(rendered.files["gui.json"].clone()).expect("UTF-8");
    assert!(json_text.contains("\"edit_look\""));
    assert!(json_text.contains("\"picture_kind\""));
    assert!(json_text.contains("\"in_front\""));
    assert!(json_text.contains("\"behind\""));
    assert!(json_text.contains("\"main\":"));
    let schema_text = String::from_utf8(rendered.files["gui.schema.json"].clone()).expect("UTF-8");
    assert!(!schema_text.contains("\"accept\""));
}

#[test]
fn json_export_resolves_defaults_and_theme_definitions() {
    let rendered = builtin_json_export(false);
    let model = &rendered.model;
    assert_eq!(model.format, EXPORT_FORMAT);
    assert_eq!(model.screen.width, 640);
    assert_eq!(model.screen.height, 480);
    assert!(
        model
            .theme
            .styles
            .get("dialog")
            .and_then(|style| style.color_hex.as_deref())
            .is_some()
    );
    let shop = &model.screens["shop"];
    let background = shop
        .elements
        .iter()
        .find(|element| element.id == "background")
        .expect("shop background");
    assert_eq!(background.alpha, model::ExportNumberRef::Fixed(255));
    let items = shop
        .elements
        .iter()
        .find(|element| element.id == "items")
        .expect("shop items");
    assert_eq!(items.flow, Some(model::ExportListFlow::Down));
    assert!(!model.sprites.is_empty());
}

fn test_sprite_data() -> eostudio_core::gui::GuiData {
    use std::collections::BTreeMap;
    let mut data = builtin().clone();
    let mut sprites = BTreeMap::new();
    sprites.insert(
        "a".to_owned(),
        eostudio_core::gui::SpriteDef {
            key: "a".to_owned(),
            name: "Sprite A".to_owned(),
            file: 2,
            graphic: 127,
            rect: [0, 0, 2, 2],
            transparent: eostudio_core::gui::Transparent::Black,
            states: BTreeMap::from([("hover".to_owned(), [2, 0, 2, 2])]),
            frames: None,
            slices: None,
            accept: Vec::new(),
        },
    );
    sprites.insert(
        "b".to_owned(),
        eostudio_core::gui::SpriteDef {
            key: "b".to_owned(),
            name: "Sprite B".to_owned(),
            file: 2,
            graphic: 127,
            rect: [0, 2, 2, 2],
            transparent: eostudio_core::gui::Transparent::Black,
            states: BTreeMap::new(),
            frames: Some(eostudio_core::gui::SpriteFrames {
                count: 2,
                step: [2, 0],
                ticks: 3,
            }),
            slices: None,
            accept: Vec::new(),
        },
    );
    data.sprites = sprites;
    data.values.clear();
    data.screens.clear();
    data
}

fn test_image() -> eostudio_egf::bitmap::Rgba8Image {
    use eostudio_egf::bitmap::Rgba8Image;
    let mut pixels = vec![0u8; 6 * 4 * 4];
    for y in 0..4u32 {
        for x in 0..6u32 {
            let at = ((y * 6 + x) * 4) as usize;
            pixels[at] = ((x * 30) % 256) as u8;
            pixels[at + 1] = ((y * 60) % 256) as u8;
            pixels[at + 2] = 40;
            pixels[at + 3] = 255;
        }
    }
    // Black key pixel in sprite a and in frame 1 of sprite b.
    for (x, y) in [(0u32, 0u32), (2, 2)] {
        let at = ((y * 6 + x) * 4) as usize;
        pixels[at..at + 4].copy_from_slice(&[0, 0, 0, 255]);
    }
    Rgba8Image::new(6, 4, pixels).expect("image")
}

#[test]
fn sprite_parts_apply_black_key_states_and_frame_strips() {
    use eostudio_egf::png::decode_png;
    let data = test_sprite_data();
    let mut images = SpriteImages::new();
    images.insert((2, 127), test_image());
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        pictures: GuiPictures::Parts,
        all_sprites: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(&data, &BTreeMap::new(), &images, &options).expect("export");
    assert_eq!(rendered.missing_pictures, 0);
    assert!(rendered.files.contains_key("sprites/a.png"));
    assert!(rendered.files.contains_key("sprites/a.hover.png"));
    assert!(rendered.files.contains_key("sprites/b.png"));
    let a = decode_png(&rendered.files["sprites/a.png"]).expect("PNG decodes");
    assert_eq!((a.width, a.height), (2, 2));
    assert_eq!(&a.pixels[0..4], &[0, 0, 0, 0]);
    let hover = decode_png(&rendered.files["sprites/a.hover.png"]).expect("PNG decodes");
    assert_eq!((hover.width, hover.height), (2, 2));
    assert_eq!(&hover.pixels[0..4], &[60, 0, 40, 255]);
    let b = decode_png(&rendered.files["sprites/b.png"]).expect("PNG decodes");
    assert_eq!((b.width, b.height), (4, 2));
    // Frame 0 top-left is x=0,y=2 (color 0,120,40) and frame 1 top-left is
    // the black key at x=2,y=2, now transparent.
    assert_eq!(&b.pixels[0..4], &[0, 120, 40, 255]);
    assert_eq!(&b.pixels[8..12], &[0, 0, 0, 0]);
    let sprite = &rendered.model.sprites["a"];
    let cut = &sprite.cuts["hover"];
    assert_eq!(cut.image.as_deref(), Some("sprites/a.hover.png"));
    assert_eq!(cut.rect, [0, 0, 2, 2]);
    assert_eq!(cut.source_rect, [2, 0, 2, 2]);
    let b_cut = &rendered.model.sprites["b"].cuts["normal"];
    assert_eq!(b_cut.frame_step, [2, 0]);
    assert_eq!(b_cut.source_frame_step, [2, 0]);
}

#[test]
fn sprite_sheet_keeps_source_rectangles() {
    use eostudio_egf::png::decode_png;
    let data = test_sprite_data();
    let mut images = SpriteImages::new();
    images.insert((2, 127), test_image());
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        pictures: GuiPictures::Sheet,
        all_sprites: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(&data, &BTreeMap::new(), &images, &options).expect("export");
    assert!(rendered.files.contains_key("gui.json"));
    assert!(rendered.files.contains_key("sprites/gfx002-127.png"));
    assert_eq!(
        rendered
            .files
            .keys()
            .filter(|path| path.starts_with("sprites/"))
            .count(),
        1
    );
    let sheet = decode_png(&rendered.files["sprites/gfx002-127.png"]).expect("PNG decodes");
    assert_eq!((sheet.width, sheet.height), (6, 4));
    assert_eq!(&sheet.pixels[0..4], &[0, 0, 0, 0]);
    let a = &rendered.model.sprites["a"].cuts["hover"];
    assert_eq!(a.image.as_deref(), Some("sprites/gfx002-127.png"));
    assert_eq!(a.rect, [2, 0, 2, 2]);
    assert_eq!(a.source_rect, [2, 0, 2, 2]);
    let b = &rendered.model.sprites["b"].cuts["normal"];
    assert_eq!(b.frame_step, [2, 0]);
    assert_eq!(b.rect, [0, 2, 2, 2]);
}

#[test]
fn missing_game_graphics_leave_metadata_without_panicking() {
    let data = test_sprite_data();
    let options = GuiExportOptions {
        all_sprites: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(&data, &BTreeMap::new(), &SpriteImages::new(), &options)
        .expect("export without pictures");
    assert_eq!(rendered.missing_pictures, 2);
    assert!(
        rendered
            .files
            .keys()
            .all(|path| !path.starts_with("sprites/"))
    );
    assert!(rendered.model.sprites["a"].cuts["normal"].image.is_none());
}

#[test]
fn nine_part_slices_export_to_json_xml_schemas_and_guide() {
    use eostudio_core::gui::{SpriteDef, Transparent};
    let mut data = builtin().clone();
    data.sprites.insert(
        "any-size-window".to_owned(),
        SpriteDef {
            key: "any-size-window".to_owned(),
            name: "Any Size Window".to_owned(),
            file: 2,
            graphic: 127,
            rect: [0, 0, 30, 20],
            transparent: Transparent::Black,
            states: BTreeMap::new(),
            frames: None,
            slices: Some([8, 5, 7, 4]),
            accept: Vec::new(),
        },
    );
    let json_options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        all_sprites: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(&data, &BTreeMap::new(), &SpriteImages::new(), &json_options)
        .expect("JSON export");
    let sprite = &rendered.model.sprites["any-size-window"];
    assert_eq!(sprite.slices, Some([8, 5, 7, 4]));
    let json_text = String::from_utf8(rendered.files["gui.json"].clone()).expect("UTF-8");
    assert!(json_text.contains("\"slices\": [\n"));
    let parsed = json::read_json(&rendered.files["gui.json"]).expect("JSON parses");
    assert_eq!(parsed, rendered.model);
    schema::validate_json_document(&json_text, &schema::json_schema().expect("JSON Schema"))
        .expect("JSON with slices validates");

    let xml_options = GuiExportOptions {
        format: GuiExportFormat::Xml,
        include_previews: true,
        all_sprites: true,
        ..GuiExportOptions::default()
    };
    let xml = render_gui_export(&data, &BTreeMap::new(), &SpriteImages::new(), &xml_options)
        .expect("XML export");
    let xml_files: BTreeMap<String, Vec<u8>> = xml
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".xml"))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect();
    let shared = String::from_utf8(xml_files["gui/shared.xml"].clone()).expect("UTF-8");
    assert!(shared.contains("<slices t=\"a\">"));
    let parsed_xml = xml::read_xml(&xml_files).expect("XML parses");
    assert_eq!(
        parsed_xml.sprites["any-size-window"].slices,
        Some([8, 5, 7, 4])
    );
    assert_eq!(parsed_xml, xml.model);
    schema::validate_xml_documents(&xml.files, &schema::xsd().expect("XSD"))
        .expect("XML with slices validates");

    let guide = String::from_utf8(rendered.files["GUIDE.md"].clone()).expect("UTF-8");
    assert!(guide.contains("### Nine-part sprites (`slices`)"));
    assert!(guide.contains("Small picture-free example"));
    assert!(guide.contains("dest_middle_w"));
    assert!(guide.contains("slices = [left, top, right, bottom]"));
    let schema_text = String::from_utf8(rendered.files["gui.schema.json"].clone()).expect("UTF-8");
    assert!(schema_text.contains("\"slices\""));
}

#[test]
fn generated_schemas_validate_json_and_xml_exports() {
    let json_schema = schema::json_schema().expect("JSON Schema generated");
    assert!(json_schema.contains("https://json-schema.org/draft/2020-12/schema"));
    let json = builtin_json_export(true);
    assert_eq!(
        String::from_utf8(json.files["gui.schema.json"].clone()).expect("UTF-8"),
        json_schema
    );
    schema::validate_json_document(
        std::str::from_utf8(&json.files["gui.json"]).expect("UTF-8"),
        &json_schema,
    )
    .expect("JSON export validates against gui.schema.json");

    let xsd_text = schema::xsd().expect("XSD generated");
    let xml = builtin_xml_export();
    assert_eq!(
        String::from_utf8(xml.files["gui.xsd"].clone()).expect("UTF-8"),
        xsd_text
    );
    schema::validate_xml_documents(&xml.files, &xsd_text)
        .expect("XML export validates against gui.xsd");
}

#[test]
fn schema_rejects_an_unknown_field() {
    let json_schema = schema::json_schema().expect("schema");
    let json = builtin_json_export(false);
    let mut value: serde_json::Value =
        serde_json::from_slice(&json.files["gui.json"]).expect("JSON");
    value
        .as_object_mut()
        .expect("object")
        .insert("surprise".to_owned(), serde_json::Value::Bool(true));
    let text = serde_json::to_string(&value).expect("JSON");
    assert!(schema::validate_json_document(&text, &json_schema).is_err());
}

#[test]
fn schema_files_are_deterministic() {
    assert_eq!(
        schema::json_schema().expect("schema"),
        schema::json_schema().expect("schema")
    );
    assert_eq!(schema::xsd().expect("XSD"), schema::xsd().expect("XSD"));
}

#[test]
fn guide_is_generated_from_the_data_and_is_deterministic() {
    let rendered = builtin_json_export(false);
    let guide = String::from_utf8(rendered.files["GUIDE.md"].clone()).expect("UTF-8");
    assert!(guide.contains("## Coordinates and rectangles"));
    assert!(guide.contains("whole(50 * 3 / 15) = 10"));
    assert!(guide.contains("## Element kinds"));
    assert!(guide.contains("`credits-scroll`"));
    assert!(guide.contains("### Values"));
    assert!(guide.contains("### Actions"));
    assert!(guide.contains("### Messages"));
    assert!(guide.contains("### Sounds"));
    assert!(guide.contains("shop.items"));
    assert!(guide.contains("menu.account-create"));
    assert!(guide.contains("button-click"));
    assert!(guide.contains("credits-scroll"));
    assert!(guide.contains("MS Sans Serif"));
    assert!(guide.contains("own Endless Online game files"));
    assert!(rendered.files.contains_key("LICENSE.txt"));
    let again = builtin_json_export(false);
    assert_eq!(rendered.files["GUIDE.md"], again.files["GUIDE.md"]);
}

#[test]
fn guide_is_written_for_a_csharp_client_without_internal_references() {
    let rendered = builtin_json_export(false);
    let guide = String::from_utf8(rendered.files["GUIDE.md"].clone()).expect("UTF-8");
    for banned in [
        "EO Studio",
        "eo-verity",
        "EOSERV",
        "etheos",
        "reoserv",
        ".cpp",
        "Gfx_",
        "TMainForm",
        "bevel",
        "evaluator",
        "recorder",
        "preset",
        "built-in",
        "Try It",
        "docs/",
        "crates/",
        "Ctrl_",
        "Sys_",
        "Config::",
        "Packetproces",
        "NetClient",
        "StatusController",
        "DialogText_",
        "Tooltip::",
        "::",
    ] {
        assert!(
            !guide.contains(banned),
            "guide contains internal term {banned:?}"
        );
    }
    for wanted in [
        "## Quick start for a C# client",
        "## Coordinates and rectangles",
        "## Drawing order and visibility",
        "## Conditions, cases and conditional visibility",
        "## Values, templates, looks and strings",
        "## Theme, text drawing, fonts and colors",
        "## Element kinds",
        "## Client behaviors and input rules",
        "## Server responsibilities",
        "## Messages, texts, sounds and status bar",
        "## Actions and effects",
        "MS Sans Serif",
        "Arial",
        "cell height",
        "transparent",
        "color key",
        "to the server",
    ] {
        assert!(guide.contains(wanted), "guide lacks {wanted:?}");
    }
}

#[test]
fn guide_can_be_left_out() {
    let options = GuiExportOptions {
        include_guide: false,
        include_example: false,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(builtin(), &BTreeMap::new(), &SpriteImages::new(), &options)
        .expect("export");
    assert!(!rendered.files.contains_key("GUIDE.md"));
}

#[test]
fn example_viewer_files_are_generated_and_self_contained() {
    let rendered = builtin_json_export(true);
    assert!(rendered.files.contains_key("example/index.html"));
    assert!(rendered.files.contains_key("example/viewer.js"));
    assert!(rendered.files.contains_key("example/gui.js"));
    let index = String::from_utf8(rendered.files["example/index.html"].clone()).expect("UTF-8");
    let viewer = String::from_utf8(rendered.files["example/viewer.js"].clone()).expect("UTF-8");
    let gui_js = String::from_utf8(rendered.files["example/gui.js"].clone()).expect("UTF-8");
    assert!(index.contains("<canvas id=\"screen-canvas\" width=\"640\" height=\"480\">"));
    assert!(index.contains("<script src=\"gui.js\"></script>"));
    assert!(index.contains("<script src=\"viewer.js\"></script>"));
    assert!(index.contains("<select id=\"zoom-select\">"));
    assert!(index.contains("<option value=\"1\">1x</option>"));
    assert!(index.contains("<option value=\"2\">2x</option>"));
    assert!(index.contains("class=\"stage\""));
    assert!(viewer.contains("function fitZoom("));
    assert!(!index.contains("http://"));
    assert!(!index.contains("https://"));
    assert!(!viewer.contains("fetch("));
    assert!(!viewer.contains("fillText(item.name"));
    assert!(gui_js.starts_with("window.GUI_EXPORT = {"));
    assert!(viewer.contains("evaluatePreview"));
    let again = builtin_json_export(true);
    assert_eq!(
        rendered.files["example/gui.js"],
        again.files["example/gui.js"]
    );
    assert_eq!(
        rendered.files["example/viewer.js"],
        again.files["example/viewer.js"]
    );
}

#[test]
fn viewer_contains_no_preset_screen_keys_or_graphic_numbers() {
    use eostudio_core::gui::builtin_for_preset;

    let viewer = include_str!("viewer.js");
    let presets = [builtin(), builtin_for_preset("0.0.28")];
    for data in &presets {
        for key in data.screens.keys() {
            for quote in ['"', '\'', '`'] {
                let needle = format!("{quote}{key}{quote}");
                assert!(
                    !viewer.contains(&needle),
                    "viewer.js contains the preset screen key {needle}"
                );
            }
        }
    }
    let mut graphic_numbers = std::collections::BTreeSet::new();
    for data in &presets {
        for sprite in data.sprites.values() {
            if sprite.graphic > 0 {
                graphic_numbers.insert(i64::from(sprite.graphic));
            }
        }
    }
    let chars: Vec<char> = viewer.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].is_ascii_digit()
            && (index == 0
                || !(chars[index - 1].is_ascii_alphanumeric()
                    || chars[index - 1] == '_'
                    || chars[index - 1] == '.'))
        {
            let start = index;
            while index < chars.len() && chars[index].is_ascii_digit() {
                index += 1;
            }
            let followed_by_identifier = index < chars.len()
                && (chars[index].is_ascii_alphanumeric() || chars[index] == '_');
            if !followed_by_identifier
                && let Ok(number) = chars[start..index]
                    .iter()
                    .collect::<String>()
                    .parse::<i64>()
                && graphic_numbers.contains(&number)
            {
                panic!("viewer.js contains the preset graphic number {number}");
            }
        } else {
            index += 1;
        }
    }
}

#[test]
fn project_overlay_exports_own_screen_picture_value_and_changed_original() {
    use eostudio_core::gui::{
        ActionDef, GuiProject, GuiValue, PictureKind, SpriteDef, Transparent, ValueDef, ValueType,
    };
    use eostudio_egf::bitmap::Rgba8Image;

    let base = builtin();
    let mut project = GuiProject::default();

    let mut theme = base.theme.clone();
    theme.picture_kinds.insert(
        "own-mark".to_owned(),
        PictureKind {
            graphic: 23,
            multiply: 2,
            add: 100,
            frames: 1,
            ..Default::default()
        },
    );
    project.theme = Some(theme);

    let mut values = base.values.clone();
    values.insert(
        "own.graphic".to_owned(),
        ValueDef {
            key: "own.graphic".to_owned(),
            name: "Own picture".to_owned(),
            kind: ValueType::Graphic,
            description: "A project picture".to_owned(),
            details: String::new(),
            sample: Some(GuiValue::Number(7)),
            fields: Vec::new(),
            choices: Vec::new(),
        },
    );
    values.insert(
        "own.message".to_owned(),
        ValueDef {
            key: "own.message".to_owned(),
            name: "Own message".to_owned(),
            kind: ValueType::Text,
            description: "A project value".to_owned(),
            details: String::new(),
            sample: Some(GuiValue::Text("Project value".to_owned())),
            fields: Vec::new(),
            choices: Vec::new(),
        },
    );
    let item = |name: &str, icon: i64, price: i64| {
        let mut map = BTreeMap::new();
        map.insert("item.name".to_owned(), GuiValue::Text(name.to_owned()));
        map.insert("item.icon".to_owned(), GuiValue::Number(icon));
        map.insert("item.price".to_owned(), GuiValue::Number(price));
        map.insert("item.visible".to_owned(), GuiValue::Flag(true));
        GuiValue::Map(map)
    };
    values.insert(
        "own.items".to_owned(),
        ValueDef {
            key: "own.items".to_owned(),
            name: "Own items".to_owned(),
            kind: ValueType::List,
            description: "Items shown on the own screen".to_owned(),
            details: String::new(),
            sample: Some(GuiValue::List(vec![
                item("Alpha Item", 36, 10),
                item("Beta Item", 38, 20),
            ])),
            fields: Vec::new(),
            choices: Vec::new(),
        },
    );
    values.insert(
        "own.progress".to_owned(),
        ValueDef {
            key: "own.progress".to_owned(),
            name: "Own progress".to_owned(),
            kind: ValueType::Number,
            description: "Progress bar value".to_owned(),
            details: String::new(),
            sample: Some(GuiValue::Number(75)),
            fields: Vec::new(),
            choices: Vec::new(),
        },
    );
    values.insert(
        "own.text".to_owned(),
        ValueDef {
            key: "own.text".to_owned(),
            name: "Own text".to_owned(),
            kind: ValueType::Text,
            description: "Text box value".to_owned(),
            details: String::new(),
            sample: Some(GuiValue::Text("Own text".to_owned())),
            fields: Vec::new(),
            choices: Vec::new(),
        },
    );
    project.values = Some(values);

    let mut actions = base.actions.clone();
    actions.insert(
        "own.action".to_owned(),
        ActionDef {
            key: "own.action".to_owned(),
            name: "Own Action".to_owned(),
            description: "Runs the own screen action.".to_owned(),
            details: String::new(),
            opens: Vec::new(),
            closes: Vec::new(),
            messages: Vec::new(),
        },
    );
    project.actions = Some(actions);

    let mut sprites = base.sprites.clone();
    sprites.insert(
        "own.button".to_owned(),
        SpriteDef {
            key: "own.button".to_owned(),
            name: "Own button".to_owned(),
            file: 2,
            graphic: 127,
            rect: [0, 0, 4, 4],
            transparent: Transparent::Black,
            states: BTreeMap::new(),
            frames: None,
            slices: None,
            accept: Vec::new(),
        },
    );
    project.sprites = Some(sprites);

    project
        .set_file_text(
            "screens/own-screen.toml",
            r##"key = "own-screen"
name = "Own Screen"
kind = "screen"
rect = [0, 0, 420, 300]
layer = 100

[[element]]
id = "title"
name = "Own title"
kind = "label"
rect = [4, 4, 180, 14]
text = "{own.message}"
style = "dialog"

[[element]]
id = "icon"
name = "Own sprite"
kind = "image"
rect = [4, 24, 4, 4]
sprite = "own.button"

[[element]]
id = "picture"
name = "Own picture"
kind = "picture"
rect = [20, 24, 18, 18]
value = "own.graphic"
picture_kind = "own-mark"

[[element]]
id = "list-background"
name = "List Background"
kind = "fill"
rect = [4, 48, 146, 80]
color = "#241a12"
alpha = 210

[[element]]
id = "own-list"
name = "Own List"
kind = "list"
rect = [6, 50, 140, 76]
source = "own.items"
rows = 2
columns = 1
cell = [140, 37]
flow = "down"

[[element]]
id = "own-list-slot"
name = "Own List Slot"
kind = "image"
parent = "own-list"
rect = [2, 2, 64, 32]
sprite = "shop.item-slot"

[[element]]
id = "own-list-picture"
name = "Own List Picture"
kind = "picture"
parent = "own-list"
rect = [2, 2, 64, 32]
value = "item.icon"
picture_kind = "item-ground"
when = [{ value = "item.visible", is = true }]

[[element]]
id = "own-list-name"
name = "Own List Name"
kind = "label"
parent = "own-list"
rect = [70, 6, 68, 14]
text = "{item.name|capitalize}"
style = "dialog"

[[element]]
id = "own-list-price"
name = "Own List Price"
kind = "label"
parent = "own-list"
rect = [70, 20, 68, 14]
text = "{text:game.Price}: {item.price}"
style = "dialog"

[[element]]
id = "own-list-scroll"
name = "Own List Scroll Bar"
kind = "scrollbar"
rect = [146, 50, 16, 76]
target = "own-list"
up = { rect = [146, 50, 16, 15], hit = [146, 50, 16, 16], sprite = "shop.scroll-up", action = "shop.scroll-up" }
down = { rect = [146, 111, 16, 15], hit = [146, 111, 16, 16], sprite = "shop.scroll-down", action = "shop.scroll-down" }
thumb = { rect = [146, 65, 16, 15], hit = [146, 65, 16, 16], sprite = "shop.scroll-thumb", action = "menu.text-thumb-drag" }
travel = 46
step = 1
repeat = 4

[[element]]
id = "grid-background"
name = "Grid Background"
kind = "fill"
rect = [160, 48, 132, 80]
color = "#2a2118"

[[element]]
id = "slot-grid"
name = "Item Slot Grid"
kind = "list"
rect = [160, 48, 132, 80]
source = "own.items"
rows = 2
columns = 3
cell = [26, 26]
flow = "down"

[[element]]
id = "slot-icon"
name = "Slot Picture"
kind = "picture"
parent = "slot-grid"
rect = [0, 0, 26, 26]
value = "item.icon"
picture_kind = "item-icon"
when = [{ value = "item.visible", is = true }]

[[element]]
id = "progress-background"
name = "Progress Background"
kind = "fill"
rect = [296, 48, 100, 8]
color = "#1d140d"

[[element]]
id = "progress-bar"
name = "Progress Bar"
kind = "bar"
rect = [296, 49, 100, 5]
value = "own.progress"
max = 100
length = 100
direction = { value = "right" }
sprite = "panels.status-bar-fill-0"

[[element]]
id = "own-text"
name = "Own Text Box"
kind = "edit"
rect = [296, 70, 100, 21]
style = "edits"
value = "own.text"
max_length = 32
filter = "any"
border = true
background = true
lines = 1

[[element]]
id = "own-button"
name = "Own Action Button"
kind = "button"
rect = [296, 100, 90, 28]
caption = "Run"
action = "own.action"
sprite = "game.button-4"

[[preview]]
name = "own"
main = true
[preview.values]
"own.graphic" = 7
"own.message" = "Project value"
"##,
        )
        .expect("own screen parses");

    let mut changed_shop = base.screens["shop"].clone();
    let title = changed_shop
        .elements
        .iter_mut()
        .find(|element| element.id == "title")
        .expect("shop title");
    title.text = Some("Project shop".to_owned());
    project.screens.insert("shop".to_owned(), changed_shop);

    let data = project.merged(base);
    let mut images = SpriteImages::new();
    images.insert(
        (2, 127),
        Rgba8Image::new(4, 4, [12, 34, 56, 255].repeat(16)).expect("sprite image"),
    );
    images.insert(
        (23, 114),
        Rgba8Image::new(3, 3, [200, 10, 20, 255].repeat(9)).expect("picture image"),
    );
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        include_pictures: true,
        ..GuiExportOptions::default()
    };
    let rendered =
        render_gui_export(&data, &BTreeMap::new(), &images, &options).expect("project export");
    let model = &rendered.model;
    assert!(model.screens.contains_key("own-screen"));
    assert_eq!(
        model.screens["shop"]
            .elements
            .iter()
            .find(|element| element.id == "title")
            .and_then(|element| element.text.as_deref()),
        Some("Project shop")
    );
    assert_eq!(
        model.screens["own-screen"]
            .elements
            .iter()
            .find(|element| element.id == "title")
            .and_then(|element| element.text.as_deref()),
        Some("{own.message}")
    );
    assert_eq!(
        model.values["own.message"]
            .sample
            .as_ref()
            .and_then(|value| value.text()),
        Some("Project value")
    );
    let own_screen = &model.screens["own-screen"];
    let own_element = |id: &str| {
        own_screen
            .elements
            .iter()
            .find(|element| element.id == id)
            .unwrap_or_else(|| panic!("own screen element {id}"))
    };
    assert_eq!(own_element("own-list").kind, ExportElementKind::List);
    assert_eq!(own_element("slot-grid").kind, ExportElementKind::List);
    assert_eq!(own_element("progress-bar").kind, ExportElementKind::Bar);
    assert_eq!(own_element("own-text").kind, ExportElementKind::Edit);
    assert_eq!(own_element("own-button").kind, ExportElementKind::Button);
    assert_eq!(
        own_element("own-button").action.as_deref(),
        Some("own.action")
    );
    assert_eq!(
        own_element("own-list-picture").parent.as_deref(),
        Some("own-list")
    );
    assert_eq!(
        own_element("slot-icon").parent.as_deref(),
        Some("slot-grid")
    );
    assert_eq!(
        own_element("progress-bar").value.as_deref(),
        Some("own.progress")
    );
    assert_eq!(own_element("own-text").value.as_deref(), Some("own.text"));
    assert!(own_element("own-list").source.as_deref() == Some("own.items"));
    assert!(
        own_screen
            .elements
            .iter()
            .filter(|element| element.parent.as_deref() == Some("own-list"))
            .count()
            >= 4
    );
    let own_progress = model
        .values
        .get("own.progress")
        .and_then(|value| value.sample.as_ref())
        .and_then(ExportValue::number);
    assert_eq!(own_progress, Some(75));
    assert_eq!(
        model.values["own.text"]
            .sample
            .as_ref()
            .and_then(ExportValue::text),
        Some("Own text")
    );
    assert_eq!(model.actions["own.action"].name, "Own Action");
    assert_eq!(
        model.actions["own.action"].description,
        "Runs the own screen action."
    );
    assert!(model.sprites.contains_key("own.button"));
    assert!(model.theme.picture_kind.contains_key("own-mark"));
    let picture = model
        .pictures
        .get("own-mark-7")
        .unwrap_or_else(|| panic!("pictures: {:?}", model.pictures.keys().collect::<Vec<_>>()));
    assert_eq!(picture.file, Some(23));
    assert_eq!(picture.resource, Some(114));
    assert_eq!(picture.image.as_deref(), Some("pictures/own-mark-7.png"));
    assert!(rendered.files.contains_key("pictures/own-mark-7.png"));
    assert!(rendered.files.contains_key("sprites/own.button.png"));
    let parsed = json::read_json(&rendered.files["gui.json"]).expect("JSON parses");
    assert_eq!(&parsed, model);

    let builtin_options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        include_pictures: true,
        ..GuiExportOptions::default()
    };
    let builtin_rendered = render_gui_export(
        builtin(),
        &BTreeMap::new(),
        &SpriteImages::new(),
        &builtin_options,
    )
    .expect("builtin export");
    for (key, screen) in &builtin_rendered.model.screens {
        if key == "shop" || key == "own-screen" {
            continue;
        }
        assert_eq!(
            &model.screens[key], screen,
            "unchanged screen {key} differs from the built-in export"
        );
    }

    let xml_options = GuiExportOptions {
        format: GuiExportFormat::Xml,
        include_previews: true,
        include_pictures: true,
        ..GuiExportOptions::default()
    };
    let xml = render_gui_export(&data, &BTreeMap::new(), &images, &xml_options)
        .expect("project XML export");
    assert!(xml.files.contains_key("gui/own-screen.xml"));
    assert!(xml.files.contains_key("gui/shop.xml"));
    assert!(xml.files.contains_key("sprites/own.button.png"));
    assert!(xml.files.contains_key("pictures/own-mark-7.png"));
    let xml_files: BTreeMap<String, Vec<u8>> = xml
        .files
        .iter()
        .filter(|(path, _)| path.ends_with(".xml"))
        .map(|(path, bytes)| (path.clone(), bytes.clone()))
        .collect();
    let parsed_xml = xml::read_xml(&xml_files).expect("project XML parses");
    assert_eq!(parsed_xml, xml.model);
    let builtin_xml = render_gui_export(
        builtin(),
        &BTreeMap::new(),
        &SpriteImages::new(),
        &xml_options,
    )
    .expect("builtin XML export");
    for key in ["main-menu", "panel-inventory", "character-select"] {
        let path = format!("gui/{key}.xml");
        assert_eq!(
            xml.files[&path], builtin_xml.files[&path],
            "unchanged screen {key} differs in XML"
        );
    }

    let node_available = std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if node_available {
        let dir = std::env::temp_dir().join(format!(
            "eostudio-own-screen-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos())
        ));
        std::fs::create_dir_all(&dir).expect("create temp folder");
        let json_path = dir.join("gui.json");
        std::fs::write(&json_path, &rendered.files["gui.json"]).expect("write gui.json");
        let script = r#"
const fs = require("fs");
const viewer = require(process.argv[2]);
const data = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
function assert(value, message) { if (!value) throw new Error(message); }
assert(data.actions["own.action"] && data.actions["own.action"].name === "Own Action",
  "own action exported");
const screen = data.screens["own-screen"];
assert(screen, "own screen exported");
const preview = screen.previews.find((item) => item.main);
assert(preview && preview.name === "own", "own preview exported");
const state = viewer.forPreview(data, "own-screen", preview);
const result = viewer.evaluateWithHits(data, state);
const items = result.items;
const elements = new Set(items.map((item) => item.element));
for (const id of ["own-list-slot", "own-list-picture", "own-list-name", "own-list-price",
  "slot-icon", "progress-bar", "own-text", "own-button"]) {
  assert(elements.has(id), `own screen draws ${id}`);
}
const texts = items.filter((item) => item.kind === "text").map((item) => item.text);
for (const text of ["Alpha Item", "Beta Item", ": 10", ": 20", "Own text"]) {
  assert(texts.includes(text), `own screen text ${JSON.stringify(text)} in ${JSON.stringify(texts)}`);
}
assert(items.some((item) => item.kind === "sprite" && item.element === "progress-bar"),
  "progress bar draws its fill sprite");
assert(items.some((item) => item.kind === "graphic" && item.element === "own-list-picture"),
  "list draws its item pictures");
assert(items.some((item) => item.kind === "graphic" && item.element === "slot-icon"),
  "slot grid draws its item pictures");
assert(items.filter((item) => item.kind === "graphic" && item.element === "slot-icon").length === 2,
  "slot grid draws one picture per own item");
const button = result.hits.find((hit) => hit.element === "own-button" && hit.action === "own.action");
assert(button, "own action button is clickable");
const game = viewer.createGame(data);
game.startGame("own-screen");
assert(game.clickArea(button), "own action button click handled");
assert(game.lastActionKey === "own.action", "own action ran");
assert(data.actions[game.lastActionKey].description === "Runs the own screen action.",
  "own action description shown");
console.log("own screen ok");
"#;
        let script_path = dir.join("own-screen.js");
        std::fs::write(&script_path, script).expect("write node script");
        let output = std::process::Command::new("node")
            .arg(&script_path)
            .arg(
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("src/gui_export/viewer.js"),
            )
            .arg(&json_path)
            .output()
            .expect("run node");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            output.status.success(),
            "own screen viewer check failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn sprite_export_twice_is_identical_in_both_picture_modes() {
    let data = test_sprite_data();
    let mut images = SpriteImages::new();
    images.insert((2, 127), test_image());
    for pictures in [GuiPictures::Parts, GuiPictures::Sheet] {
        let options = GuiExportOptions {
            format: GuiExportFormat::Json,
            pictures,
            all_sprites: true,
            ..GuiExportOptions::default()
        };
        let first = render_gui_export(&data, &BTreeMap::new(), &images, &options).expect("first");
        let second = render_gui_export(&data, &BTreeMap::new(), &images, &options).expect("second");
        assert_eq!(first.model, second.model);
        assert_eq!(first.files, second.files);
    }
}

#[test]
fn builtin_export_carries_effects_and_one_scrollbar_position_name() {
    let rendered = builtin_json_export(false);
    let model = &rendered.model;
    let pick = model
        .actions
        .get("shop.show-buy")
        .expect("shop.show-buy action");
    assert!(
        pick.effects
            .iter()
            .any(|effect| matches!(effect.kind, model::ExportEffectKind::Page { .. }))
    );
    let shop = &model.screens["shop"];
    let scrollbar = shop
        .elements
        .iter()
        .find(|element| element.id == "scrollbar")
        .expect("shop scrollbar");
    assert!(scrollbar.position.is_some());
    let json_text = String::from_utf8(rendered.files["gui.json"].clone()).expect("UTF-8");
    assert!(json_text.contains("\"effects\""));
    assert!(json_text.contains("\"bar_colors\""));
    assert!(json_text.contains("\"position\""));
    assert!(!json_text.contains("\"offset\": \""));
}

#[test]
fn sample_game_and_figure_pictures_export_with_resource_formulas() {
    use crate::gui_export::pictures::FigureImages;
    use eostudio_egf::png::decode_png;

    let data = builtin();
    let defs = picture_defs(data);
    assert_eq!(defs["item-icon-36"].file, Some(23));
    assert_eq!(defs["item-icon-36"].resource, Some(172));
    assert_eq!(defs["item-ground-29"].resource, Some(157));
    assert_eq!(defs["spell-icon-1"].file, Some(25));
    assert_eq!(defs["spell-icon-1"].resource, Some(101));
    assert_eq!(defs["spell-icon-1"].frame_count, 2);
    assert_eq!(defs["memo-npc-1"].file, Some(21));
    assert_eq!(defs["memo-npc-1"].resource, Some(101));
    assert!(defs.contains_key("figure-barber.preview"));
    assert_eq!(
        defs["figure-barber.preview"].value.as_deref(),
        Some("barber.preview")
    );
    assert_eq!(
        defs["figure-barber.preview"]
            .figure
            .as_ref()
            .map(|figure| figure.hair_style),
        Some(3)
    );

    let mut images = SpriteImages::new();
    // 68x32 two-frame spell icon with a unique color per frame.
    let mut spell_pixels = vec![0u8; 68 * 32 * 4];
    for y in 0..32u32 {
        for x in 0..68u32 {
            let at = ((y * 68 + x) * 4) as usize;
            let (red, green, blue) = if x < 34 { (200, 40, 20) } else { (20, 40, 200) };
            spell_pixels[at..at + 4].copy_from_slice(&[red, green, blue, 255]);
        }
    }
    images.insert(
        (25, 101),
        eostudio_egf::bitmap::Rgba8Image::new(68, 32, spell_pixels).expect("spell strip"),
    );
    // 2x2 item picture with a black key pixel.
    images.insert(
        (23, 172),
        eostudio_egf::bitmap::Rgba8Image::new(
            2,
            2,
            vec![
                250, 220, 30, 255, 0, 0, 0, 255, 0, 0, 0, 255, 250, 220, 30, 255,
            ],
        )
        .expect("item image"),
    );
    let mut figures = FigureImages::new();
    figures.insert(
        "barber.preview".to_owned(),
        eostudio_egf::bitmap::Rgba8Image::new(68, 84, [10, 20, 30, 255].repeat(68 * 84))
            .expect("figure image"),
    );
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        include_pictures: true,
        ..GuiExportOptions::default()
    };
    let rendered =
        render_gui_export_with_figures(data, &BTreeMap::new(), &images, &figures, &options)
            .expect("export with pictures");
    let item = &rendered.model.pictures["item-icon-36"];
    assert_eq!(item.image.as_deref(), Some("pictures/item-icon-36.png"));
    assert_eq!(item.rect, [0, 0, 2, 2]);
    let item_png = decode_png(&rendered.files["pictures/item-icon-36.png"]).expect("PNG decodes");
    assert_eq!(&item_png.pixels[4..8], &[0, 0, 0, 0]);
    let spell = &rendered.model.pictures["spell-icon-1"];
    assert_eq!(spell.image.as_deref(), Some("pictures/spell-icon-1.png"));
    assert_eq!(spell.rect, [0, 0, 34, 32]);
    assert_eq!(spell.frame_step, [34, 0]);
    let spell_png = decode_png(&rendered.files["pictures/spell-icon-1.png"]).expect("PNG decodes");
    assert_eq!(&spell_png.pixels[0..4], &[200, 40, 20, 255]);
    assert_eq!(&spell_png.pixels[34 * 4..34 * 4 + 4], &[20, 40, 200, 255]);
    let figure = &rendered.model.pictures["figure-barber.preview"];
    assert_eq!(
        figure.image.as_deref(),
        Some("pictures/figure-barber.preview.png")
    );
    assert_eq!(figure.rect, [0, 0, 68, 84]);
    assert!(
        rendered
            .files
            .contains_key("pictures/figure-barber.preview.png")
    );

    let default_options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let default_rendered =
        render_gui_export_with_figures(data, &BTreeMap::new(), &images, &figures, &default_options)
            .expect("default export");
    assert!(
        default_rendered.model.pictures.contains_key("item-icon-36"),
        "sample item pictures are always exported"
    );
    assert!(
        default_rendered
            .files
            .contains_key("pictures/item-icon-36.png"),
        "sample item picture files are always exported"
    );
    assert!(
        default_rendered
            .model
            .pictures
            .contains_key("figure-barber.preview"),
        "figures stay in the default export"
    );
    assert!(
        default_rendered
            .files
            .contains_key("pictures/figure-barber.preview.png"),
        "figure files stay in the default export"
    );

    // Project records add all matching rule pictures only when requested.
    let mut record_images = images.clone();
    for resource in [1047u32, 1048] {
        record_images.insert(
            (23, resource),
            eostudio_egf::bitmap::Rgba8Image::new(2, 2, [90, 80, 70, 255].repeat(4))
                .expect("record item image"),
        );
    }
    let records: std::collections::BTreeSet<(u32, i64)> = [(23u32, 474i64)].into_iter().collect();
    let defs = picture_defs_for_records(data, &records);
    assert!(defs.contains_key("item-icon-474"));
    assert!(defs.contains_key("item-ground-474"));
    assert!(defs.contains_key("memo-item-474"));
    assert_eq!(defs["item-icon-474"].resource, Some(1048));
    let stats =
        record_picture_stats(data, &records, &record_images, &figures).expect("picture stats");
    assert_eq!(stats.files, 3);
    assert!(stats.bytes > 0, "picture stats count bytes");
    assert!(
        !default_rendered
            .model
            .pictures
            .contains_key("item-icon-474"),
        "record pictures are off by default"
    );
    let with_records = GuiExportOptions {
        include_pictures: true,
        record_pictures: records,
        ..default_options
    };
    let all_rendered = render_gui_export_with_figures(
        data,
        &BTreeMap::new(),
        &record_images,
        &figures,
        &with_records,
    )
    .expect("export with record pictures");
    assert!(all_rendered.model.pictures.contains_key("item-icon-474"));
    assert!(
        all_rendered
            .files
            .contains_key("pictures/item-icon-474.png")
    );
    assert!(
        all_rendered.files.contains_key("pictures/item-icon-36.png"),
        "sample pictures remain in the option export"
    );
}

#[test]
fn picture_defs_follow_custom_picture_kind_rules() {
    let mut data = builtin().clone();
    data.theme.picture_kinds.insert(
        "custom-item".to_owned(),
        eostudio_core::gui::PictureKind {
            graphic: 25,
            multiply: 3,
            add: 7,
            frames: 1,
            ..Default::default()
        },
    );
    for element in &mut data
        .screens
        .get_mut("panel-inventory")
        .expect("inventory")
        .elements
    {
        if element.kind == eostudio_core::gui::ElementKind::Picture
            && element.value.as_deref() == Some("item.icon")
        {
            element.picture_kind = Some("custom-item".to_owned());
        }
    }
    let defs = picture_defs(&data);
    let picture = defs.get("custom-item-36").expect("custom picture");
    assert_eq!(picture.kind, "custom-item");
    assert_eq!(picture.file, Some(25));
    assert_eq!(picture.resource, Some(36 * 3 + 7));
    assert!(picture_sources(&data).contains(&(25, 115)));
}

#[test]
fn python_reader_appendix_prints_parts_and_click_areas() {
    let rendered = builtin_json_export(false);
    let guide = String::from_utf8(rendered.files["GUIDE.md"].clone()).expect("UTF-8");
    assert!(guide.contains("## Appendix: a small Python reader"));
    assert!(guide.contains("```python"));
    assert!(guide.contains("import json"));
    let script = &rendered.files["read_export.py"];
    let lines = std::str::from_utf8(script).expect("UTF-8").lines().count();
    assert!(
        (60..=80).contains(&lines),
        "reader script has {lines} lines, expected 60..=80"
    );
    let python_available = std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !python_available {
        println!("skipping python reader run: python3 is not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!(
        "eostudio-gui-reader-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos())
    ));
    std::fs::create_dir_all(&dir).expect("create temp folder");
    let json_path = dir.join("gui.json");
    let script_path = dir.join("read_export.py");
    std::fs::write(&json_path, &rendered.files["gui.json"]).expect("write gui.json");
    std::fs::write(&script_path, script).expect("write reader");
    let output = std::process::Command::new("python3")
        .arg("-B")
        .arg(&script_path)
        .arg(&json_path)
        .arg("main-menu")
        .output()
        .expect("run python reader");
    assert!(
        output.status.success(),
        "python reader failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("screen main-menu: Main Menu"), "{stdout}");
    assert!(stdout.contains("click play"), "{stdout}");
    assert!(stdout.contains("area=[30, 320, 181, 41]"), "{stdout}");
    assert!(stdout.contains("action=menu.play"), "{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn both_presets_export_deterministically_round_trip_and_validate() {
    use eostudio_core::gui::builtin_for_preset;
    for (preset, data) in [
        ("0.3.x", builtin()),
        ("0.0.28", builtin_for_preset("0.0.28")),
    ] {
        let options_json = GuiExportOptions {
            format: GuiExportFormat::Json,
            include_previews: true,
            ..GuiExportOptions::default()
        };
        let first = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options_json)
            .expect("JSON export");
        let second = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options_json)
            .expect("JSON export again");
        assert_eq!(first.files, second.files, "{preset} deterministic files");
        assert_eq!(first.model, second.model, "{preset} deterministic model");
        let parsed = json::read_json(&first.files["gui.json"]).expect("JSON parses");
        assert_eq!(parsed, first.model, "{preset} JSON round trip");
        schema::validate_json_document(
            std::str::from_utf8(&first.files["gui.json"]).expect("UTF-8"),
            &schema::json_schema().expect("schema"),
        )
        .unwrap_or_else(|error| panic!("{preset} JSON schema: {error}"));

        let options_xml = GuiExportOptions {
            format: GuiExportFormat::Xml,
            include_previews: true,
            ..GuiExportOptions::default()
        };
        let xml = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options_xml)
            .expect("XML export");
        let xml_again =
            render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options_xml)
                .expect("XML export again");
        assert_eq!(xml.files, xml_again.files, "{preset} deterministic XML");
        let xml_files: BTreeMap<String, Vec<u8>> = xml
            .files
            .iter()
            .filter(|(path, _)| path.ends_with(".xml"))
            .map(|(path, bytes)| (path.clone(), bytes.clone()))
            .collect();
        let parsed_xml = xml::read_xml(&xml_files).expect("XML parses");
        assert_eq!(parsed_xml, xml.model, "{preset} XML round trip");
        schema::validate_xml_documents(&xml.files, &schema::xsd().expect("XSD"))
            .unwrap_or_else(|error| panic!("{preset} XML schema: {error}"));
        let guide = String::from_utf8(first.files["GUIDE.md"].clone()).expect("UTF-8");
        assert!(guide.contains("## Appendix: a small Python reader"));
    }
    assert_eq!(builtin().screens.len(), 70);
    assert_eq!(builtin_for_preset("0.0.28").screens.len(), 59);
}
