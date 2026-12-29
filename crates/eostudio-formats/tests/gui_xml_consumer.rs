//! Runs the standard-library Python XML consumer against the XML export.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use eostudio_core::gui::{
    DrawItem, DrawKind, GuiData, GuiState, builtin, builtin_for_preset, evaluate,
};
use eostudio_formats::gui_export::{
    GuiExportFormat, GuiExportOptions, SpriteImages, render_gui_export,
};

const CONSUMER: &str = include_str!("xml_consumer.py");

fn temp_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "eostudio-gui-xml-{label}-{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn item_rect(item: &DrawItem) -> [i32; 4] {
    match &item.kind {
        DrawKind::Sprite(sprite) => [sprite.x, sprite.y, sprite.width, sprite.height],
        DrawKind::Fill(fill) => fill.rect,
        DrawKind::Text(text) => [text.x, text.y, text.width, text.height],
        DrawKind::Graphic(graphic) => graphic.rect,
        DrawKind::Figure(figure) => figure.rect,
        DrawKind::Special(special) => special.rect,
    }
}

fn python_available() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn main_preview_rects(data: &GuiData, key: &str) -> Vec<[i32; 4]> {
    let screen = data.screens.get(key).expect("screen");
    let preview = screen
        .previews
        .iter()
        .find(|preview| preview.main)
        .or_else(|| screen.previews.first())
        .expect("main preview");
    let state = GuiState::for_preview(data, key, preview);
    evaluate(data, &state).iter().map(item_rect).collect()
}

#[test]
fn python_xml_consumer_matches_core_for_all_screens_and_main_preview_rects() {
    if !python_available() {
        println!("skipping XML consumer test: python3 is not installed");
        return;
    }
    for (preset, data) in [
        ("0.3.x", builtin()),
        ("0.0.28", builtin_for_preset("0.0.28")),
    ] {
        let options_xml = GuiExportOptions {
            format: GuiExportFormat::Xml,
            include_previews: true,
            ..GuiExportOptions::default()
        };
        let xml = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options_xml)
            .expect("XML export");
        let options_json = GuiExportOptions {
            format: GuiExportFormat::Json,
            include_previews: true,
            ..GuiExportOptions::default()
        };
        let json = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options_json)
            .expect("JSON export");
        let dir = temp_dir(&format!("consumer-{preset}"));
        for (path, bytes) in &xml.files {
            let target = dir.join(path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).expect("create folder");
            }
            fs::write(&target, bytes).expect("write XML file");
        }
        let script = dir.join("xml_consumer.py");
        fs::write(&script, CONSUMER).expect("write consumer script");

        let parsed = Command::new("python3")
            .arg("-B")
            .arg(&script)
            .arg("parse")
            .arg(&dir)
            .output()
            .expect("run XML consumer");
        assert!(
            parsed.status.success(),
            "XML consumer failed for {preset}: {}",
            String::from_utf8_lossy(&parsed.stderr)
        );
        let model_from_xml: serde_json::Value =
            serde_json::from_slice(&parsed.stdout).expect("consumer JSON");
        let expected_model: serde_json::Value =
            serde_json::to_value(&json.model).expect("model JSON");
        assert_eq!(
            model_from_xml, expected_model,
            "the stdlib XML consumer must read every screen of {preset} the same as the core export"
        );

        for key in data.screens.keys() {
            let drawn = Command::new("python3")
                .arg("-B")
                .arg(&script)
                .arg("main-draw")
                .arg(&dir)
                .arg(key)
                .output()
                .expect("run main preview consumer");
            assert!(
                drawn.status.success(),
                "main preview consumer failed for {preset}/{key}: {}",
                String::from_utf8_lossy(&drawn.stderr)
            );
            let rects: serde_json::Value =
                serde_json::from_slice(&drawn.stdout).expect("draw JSON");
            assert_eq!(
                rects["screen"],
                key.as_str(),
                "the consumer resolves the requested screen"
            );
            let expected_preview = data.screens[key]
                .previews
                .iter()
                .find(|preview| preview.main)
                .or_else(|| data.screens[key].previews.first())
                .map(|preview| preview.name.as_str());
            assert_eq!(rects["preview"].as_str(), expected_preview);
            assert!(
                rects["open"]
                    .as_array()
                    .is_some_and(|open| open.iter().any(|entry| entry == key)),
                "main preview open list includes {key}"
            );
            let actual: Vec<[i32; 4]> =
                serde_json::from_value(rects["rects"].clone()).expect("draw rects");
            let expected = main_preview_rects(data, key);
            assert_eq!(
                actual, expected,
                "the XML consumer draw rectangles must match the core main preview order for {preset}/{key}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn python_xml_consumer_matches_core_for_list_cell_background_sprites() {
    if !python_available() {
        println!("skipping XML list background test: python3 is not installed");
        return;
    }
    use eostudio_core::gui::{ElementKind, GuiData, Preview, Screen, ScreenKind};
    let mut data: GuiData = builtin().clone();
    let template = data
        .screens
        .values()
        .flat_map(|screen| screen.elements.iter())
        .find(|element| element.kind == ElementKind::List)
        .expect("list element template")
        .clone();
    let mut tiled = template.clone();
    tiled.id = "tile-list".to_owned();
    tiled.name = "Tiled List".to_owned();
    tiled.parent = None;
    tiled.rect = [10, 20, 104, 52];
    tiled.rows = Some(4);
    tiled.columns = Some(6);
    tiled.cell = Some([26, 26]);
    tiled.source = Some("inventory.items".to_owned());
    tiled.sprite = Some("iface.slot-highlight-1".to_owned());
    tiled.tile = true;
    tiled.when = Vec::new();
    tiled.cases = Vec::new();
    tiled.hidden = false;
    tiled.in_front = false;
    tiled.shift = Vec::new();
    tiled.clip = None;
    tiled.follow = None;
    let mut plain = tiled.clone();
    plain.id = "plain-list".to_owned();
    plain.name = "Plain List".to_owned();
    plain.rect = [130, 20, 104, 52];
    plain.tile = false;
    let screen = Screen {
        key: "list-background".to_owned(),
        name: "List Background".to_owned(),
        kind: ScreenKind::Screen,
        rect: [0, 0, 640, 480],
        draggable: None,
        layer: 100,
        wheel: false,
        behind: Vec::new(),
        closes: Vec::new(),
        pages: Vec::new(),
        when: Vec::new(),
        follow: None,
        layouts: Vec::new(),
        elements: vec![tiled, plain],
        previews: vec![Preview {
            name: "main".to_owned(),
            main: true,
            hover: None,
            hovers: Vec::new(),
            pressed: None,
            focused: None,
            open: Vec::new(),
            values: BTreeMap::new(),
        }],
    };
    data.screens.insert("list-background".to_owned(), screen);
    let options_xml = GuiExportOptions {
        format: GuiExportFormat::Xml,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let xml = render_gui_export(&data, &BTreeMap::new(), &SpriteImages::new(), &options_xml)
        .expect("XML export");
    let dir = temp_dir("list-background");
    for (path, bytes) in &xml.files {
        let target = dir.join(path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).expect("create folder");
        }
        fs::write(&target, bytes).expect("write XML file");
    }
    let script = dir.join("xml_consumer.py");
    fs::write(&script, CONSUMER).expect("write consumer script");
    let drawn = Command::new("python3")
        .arg("-B")
        .arg(&script)
        .arg("main-draw")
        .arg(&dir)
        .arg("list-background")
        .output()
        .expect("run XML consumer");
    assert!(
        drawn.status.success(),
        "XML list background consumer failed: {}",
        String::from_utf8_lossy(&drawn.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&drawn.stdout).expect("draw JSON");
    let actual: Vec<[i32; 4]> =
        serde_json::from_value(result["rects"].clone()).expect("draw rects");
    let expected = main_preview_rects(&data, "list-background");
    assert_eq!(
        actual, expected,
        "XML consumer must include tiled and untiled list background sprites before entries"
    );
    assert!(
        expected.len() >= 25,
        "24 tiled cells plus one plain sprite: {}",
        expected.len()
    );
    let _ = fs::remove_dir_all(&dir);
}
