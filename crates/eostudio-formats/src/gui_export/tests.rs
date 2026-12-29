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
        assert_eq!(shop.sample.preview.as_deref(), Some("buy"));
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
            Some("Sample Item 1")
        );
        let inventory = &model.screens["panel-inventory"];
        assert_eq!(inventory.sample.preview.as_deref(), Some("full"));
        assert!(
            inventory.sample.values.get("inventory.items").is_some_and(
                |value| matches!(value, ExportValue::List(items) if !items.is_empty())
            )
        );
        let characters = &model.screens["character-select"];
        assert_eq!(characters.sample.preview.as_deref(), Some("3-characters"));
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
            assert_eq!(shop.previews.len(), 11);
            assert_eq!(shop.previews[0].name, "menu");
            assert!(
                shop.previews
                    .iter()
                    .any(|preview| preview.main && preview.name == "buy")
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
    assert_eq!(shop.sample.preview.as_deref(), Some("buy"));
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
    assert!(!main_menu.behind.is_empty() == false || main_menu.behind.is_empty());
    assert!(main_menu.previews.iter().any(|preview| preview.main));
    let shop = &model.screens["shop"];
    assert!(shop.behind.iter().any(|key| key == "main"));
    assert_eq!(shop.sample.preview.as_deref(), Some("buy"));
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
    assert!(!index.contains("http://"));
    assert!(!index.contains("https://"));
    assert!(!viewer.contains("fetch("));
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

    let stats = sample_picture_stats(data, &images, &figures).expect("picture stats");
    assert!(stats.files > 1, "sample picture stats count files");
    assert!(stats.bytes > 0, "sample picture stats count bytes");

    let default_options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let default_rendered =
        render_gui_export_with_figures(data, &BTreeMap::new(), &images, &figures, &default_options)
            .expect("default export");
    assert!(
        !default_rendered.model.pictures.contains_key("item-icon-36"),
        "item pictures are off by default"
    );
    assert!(
        !default_rendered
            .files
            .contains_key("pictures/item-icon-36.png"),
        "item picture files are off by default"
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
