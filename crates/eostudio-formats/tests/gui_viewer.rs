//! Runs the dependency-free example viewer under Node against the real GUI
//! data and compares its draw list with `eostudio_core::gui::evaluate` for
//! every preview. Skips with a message when Node or the game data is missing.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use eostudio_core::gui::{
    Align, DrawItem, DrawKind, GuiData, GuiState, GuiValue, SettingValue, Transparent, builtin,
    builtin_for_preset, evaluate,
};
use eostudio_formats::gui_export::{
    GuiExportFormat, GuiExportOptions, SpriteImages, render_gui_export,
};
use serde_json::{Map, Value, json};

fn temp_dir(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "eostudio-gui-viewer-{label}-{}-{nanos}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn gui_value(value: &GuiValue) -> Value {
    match value {
        GuiValue::Text(text) => Value::String(text.clone()),
        GuiValue::Number(number) => json!(number),
        GuiValue::Flag(flag) => Value::Bool(*flag),
        GuiValue::List(items) => Value::Array(items.iter().map(gui_value).collect()),
        GuiValue::Map(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), gui_value(value)))
                .collect(),
        ),
    }
}

fn setting_value(value: &SettingValue) -> Value {
    match value {
        SettingValue::Text(text) => Value::String(text.clone()),
        SettingValue::Number(number) => json!(number),
        SettingValue::Flag(flag) => Value::Bool(*flag),
        SettingValue::List(items) => Value::Array(items.iter().map(setting_value).collect()),
        SettingValue::Table(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), setting_value(value)))
                .collect(),
        ),
    }
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn align_name(align: Align) -> &'static str {
    align.as_str()
}

fn transparent_name(transparent: Transparent) -> &'static str {
    transparent.as_str()
}

fn draw_item(item: &DrawItem) -> Value {
    let mut object = Map::new();
    object.insert("element".to_owned(), Value::String(item.element.clone()));
    object.insert(
        "list_entry".to_owned(),
        item.list_entry.map_or(Value::Null, |entry| json!(entry)),
    );
    object.insert(
        "clip".to_owned(),
        item.clip.map_or(Value::Null, |clip| json!(clip)),
    );
    let kind_name = match &item.kind {
        DrawKind::Sprite(sprite) => {
            object.insert("kind".to_owned(), Value::String("sprite".to_owned()));
            object.insert("file".to_owned(), json!(sprite.file));
            object.insert("graphic".to_owned(), json!(sprite.graphic));
            object.insert("src".to_owned(), json!(sprite.src));
            object.insert("x".to_owned(), json!(sprite.x));
            object.insert("y".to_owned(), json!(sprite.y));
            object.insert("width".to_owned(), json!(sprite.width));
            object.insert("height".to_owned(), json!(sprite.height));
            object.insert(
                "transparent".to_owned(),
                Value::String(transparent_name(sprite.transparent).to_owned()),
            );
            object.insert("alpha".to_owned(), json!(sprite.alpha));
            object.insert(
                "sprite_key".to_owned(),
                Value::String(sprite.sprite_key.clone()),
            );
            object.insert(
                "state".to_owned(),
                sprite
                    .state
                    .as_ref()
                    .map_or(Value::Null, |state| Value::String(state.clone())),
            );
            object.insert("frame".to_owned(), json!(sprite.frame));
            object.insert(
                "slices".to_owned(),
                sprite.slices.map_or(Value::Null, |slices| json!(slices)),
            );
            "sprite"
        }
        DrawKind::Fill(fill) => {
            object.insert("kind".to_owned(), Value::String("fill".to_owned()));
            object.insert("rect".to_owned(), json!(fill.rect));
            object.insert("color".to_owned(), Value::String(hex(fill.color)));
            object.insert("alpha".to_owned(), json!(fill.alpha));
            "fill"
        }
        DrawKind::Text(text) => {
            object.insert("kind".to_owned(), Value::String("text".to_owned()));
            object.insert("text".to_owned(), Value::String(text.text.clone()));
            object.insert("face".to_owned(), Value::String(text.face.clone()));
            object.insert("size".to_owned(), json!(text.size));
            object.insert("color".to_owned(), Value::String(hex(text.color)));
            object.insert("alpha".to_owned(), json!(text.alpha));
            object.insert("underline".to_owned(), Value::Bool(text.underline));
            object.insert("bold".to_owned(), Value::Bool(text.bold));
            object.insert("content".to_owned(), Value::Bool(text.content));
            object.insert("x".to_owned(), json!(text.x));
            object.insert("y".to_owned(), json!(text.y));
            object.insert("width".to_owned(), json!(text.width));
            object.insert("height".to_owned(), json!(text.height));
            object.insert(
                "align".to_owned(),
                Value::String(align_name(text.align).to_owned()),
            );
            "text"
        }
        DrawKind::Graphic(graphic) => {
            object.insert("kind".to_owned(), Value::String("graphic".to_owned()));
            object.insert("key".to_owned(), Value::String(graphic.key.clone()));
            object.insert("value".to_owned(), gui_value(&graphic.value));
            object.insert("rect".to_owned(), json!(graphic.rect));
            object.insert(
                "align".to_owned(),
                Value::String(align_name(graphic.align).to_owned()),
            );
            object.insert("alpha".to_owned(), json!(graphic.alpha));
            object.insert(
                "picture".to_owned(),
                json!({
                    "graphic": graphic.picture.graphic,
                    "multiply": graphic.picture.multiply,
                    "add": graphic.picture.add,
                    "frames": graphic.picture.frames,
                    "frame_width": graphic.picture.frame_width,
                    "crop": graphic.picture.crop,
                    "anchor": graphic.picture.anchor,
                    "view": graphic.picture.view,
                    "fit": graphic.picture.fit,
                    "trim_step": graphic.picture.trim_step,
                    "trim_every": graphic.picture.trim_every,
                    "trim_steps": graphic.picture.trim_steps,
                }),
            );
            object.insert("frame".to_owned(), json!(graphic.frame));
            "graphic"
        }
        DrawKind::Figure(figure) => {
            object.insert("kind".to_owned(), Value::String("figure".to_owned()));
            object.insert("value".to_owned(), gui_value(&figure.value));
            object.insert("direction".to_owned(), gui_value(&figure.direction));
            object.insert("pose".to_owned(), Value::String(figure.pose.clone()));
            object.insert("rect".to_owned(), json!(figure.rect));
            "figure"
        }
        DrawKind::Special(special) => {
            object.insert("kind".to_owned(), Value::String("special".to_owned()));
            object.insert("name".to_owned(), Value::String(special.name.clone()));
            object.insert("rect".to_owned(), json!(special.rect));
            object.insert(
                "settings".to_owned(),
                Value::Object(
                    special
                        .settings
                        .iter()
                        .map(|(key, value)| (key.clone(), setting_value(value)))
                        .collect(),
                ),
            );
            "special"
        }
    };
    let _ = kind_name;
    Value::Object(object)
}

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn preview_key(screen: &str, preview: &str) -> String {
    format!("{screen}\u{1f}{preview}")
}

fn compare_viewer_for(data: &GuiData, label: &str) -> usize {
    compare_viewer_queries(data, label, None)
}

fn compare_viewer_queries(
    data: &GuiData,
    label: &str,
    selected: Option<&BTreeSet<(String, String)>>,
) -> usize {
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options)
        .expect("export built-in data");
    let dir = temp_dir(&format!("viewer-{label}"));
    let write = |relative: &str, bytes: &[u8]| {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create folder");
        }
        fs::write(&path, bytes).expect("write temp file");
    };
    for (path, bytes) in &rendered.files {
        write(path, bytes);
    }
    let mut queries: Vec<(String, String)> = match selected {
        Some(selected) => selected.iter().cloned().collect(),
        None => data
            .screens
            .iter()
            .flat_map(|(screen_key, screen)| {
                screen
                    .previews
                    .iter()
                    .map(move |preview| (screen_key.clone(), preview.name.clone()))
            })
            .collect(),
    };
    queries.sort();
    let queries_json: Value = Value::Array(
        queries
            .iter()
            .map(|(screen, preview)| json!({ "screen": screen, "preview": preview }))
            .collect(),
    );
    write(
        "queries.json",
        serde_json::to_string(&queries_json)
            .expect("queries JSON")
            .as_bytes(),
    );
    let script = r#"
const fs = require("fs");
const viewer = require(process.argv[2]);
const data = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
const queries = JSON.parse(fs.readFileSync(process.argv[4], "utf8"));
const out = {};
for (const query of queries) {
  const screen = data.screens[query.screen];
  const preview = screen && (screen.previews || []).find((item) => item.name === query.preview);
  if (!preview) {
    console.error("missing preview " + query.screen + "/" + query.preview);
    process.exit(1);
  }
  const key = query.screen + "\u001f" + query.preview;
  out[key] = viewer.evaluatePreview(data, query.screen, preview);
}
fs.writeFileSync(process.argv[5], JSON.stringify(out));
"#;
    let script_path = dir.join("compare.js");
    fs::write(&script_path, script).expect("write node script");
    let output_path = dir.join("viewer-draw-list.json");
    let status = Command::new("node")
        .arg(&script_path)
        .arg(dir.join("example/viewer.js"))
        .arg(dir.join("gui.json"))
        .arg(dir.join("queries.json"))
        .arg(&output_path)
        .output()
        .expect("run node");
    assert!(
        status.status.success(),
        "node failed for {label}: {}\n{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&status.stderr)
    );
    let actual: Value =
        serde_json::from_slice(&fs::read(&output_path).expect("read result")).expect("viewer JSON");
    let mut expected = Map::new();
    let mut previews_checked = 0usize;
    for (screen_key, preview_name) in &queries {
        let screen = data
            .screens
            .get(screen_key)
            .unwrap_or_else(|| panic!("{label}: missing screen {screen_key}"));
        let preview = screen
            .previews
            .iter()
            .find(|preview| &preview.name == preview_name)
            .unwrap_or_else(|| panic!("{label}: missing preview {screen_key}/{preview_name}"));
        let state = GuiState::for_preview(data, screen_key, preview);
        let items = evaluate(data, &state);
        let list: Vec<Value> = items.iter().map(draw_item).collect();
        expected.insert(preview_key(screen_key, &preview.name), Value::Array(list));
        previews_checked += 1;
    }
    let actual_object = actual.as_object().expect("draw list object");
    assert!(previews_checked > 0, "no previews to compare");
    assert_eq!(
        actual_object.len(),
        previews_checked,
        "viewer returned a different number of previews for {label}"
    );
    let mut mismatches = Vec::new();
    for (key, expected_items) in &expected {
        let Some(actual_items) = actual_object.get(key) else {
            mismatches.push(format!("{key}: missing from viewer output"));
            continue;
        };
        if actual_items != expected_items {
            let expected_array = expected_items.as_array().cloned().unwrap_or_default();
            let actual_array = actual_items.as_array().cloned().unwrap_or_default();
            let mut first = None;
            for index in 0..expected_array.len().max(actual_array.len()) {
                let left = expected_array.get(index);
                let right = actual_array.get(index);
                if left != right {
                    first = Some(format!(
                        "index {index}:\n  core:   {}\n  viewer: {}",
                        left.map_or_else(|| "missing".to_owned(), Value::to_string),
                        right.map_or_else(|| "missing".to_owned(), Value::to_string)
                    ));
                    break;
                }
            }
            mismatches.push(format!(
                "{}: draw lists differ ({} core items, {} viewer items){}",
                key.replace('\u{1f}', " / "),
                expected_array.len(),
                actual_array.len(),
                first.map_or_else(String::new, |detail| format!("\n{detail}"))
            ));
        }
    }
    let _ = fs::remove_dir_all(&dir);
    assert!(
        mismatches.is_empty(),
        "{label}: viewer differs from core evaluation in {} of {} previews:\n{}",
        mismatches.len(),
        previews_checked,
        mismatches.join("\n")
    );
    println!("{label}: compared {previews_checked} previews with core evaluation");
    previews_checked
}

fn reference_screen_for(reference_screen: &str, state: &str) -> Option<&'static str> {
    match reference_screen {
        "intro" => Some("intro"),
        "main menu" => Some("main-menu"),
        "credits" => Some("credits"),
        "create account" => Some("create-account"),
        "login" => {
            if state.starts_with("account-grid-") {
                Some("account-name-grid")
            } else if state.starts_with("password-grid") {
                Some("password-grid")
            } else {
                Some("login")
            }
        }
        "password reset" => Some("password-reset"),
        "sign-up code" => Some("signup-code"),
        "character select" => Some("character-select"),
        "create character" => Some("create-character"),
        "change password" => Some("change-password"),
        "menu message box" => Some("menu-message-box"),
        "menu text window" => Some("menu-text-window"),
        "loading" => Some("menu-loading"),
        "main screen" | "status bar" => Some("main"),
        "panel chat" => Some("panel-chat"),
        "panel inventory" => Some("panel-inventory"),
        "panel spells" => Some("panel-spells"),
        "panel skills" => Some("panel-skills"),
        "panel status" => Some("panel-status"),
        "panel players" => Some("panel-playerlist"),
        "panel group" => Some("panel-group"),
        "panel settings" => Some("panel-settings"),
        "panel help" => Some("panel-help"),
        "panel news" => Some("panel-news"),
        "window quest" => Some("quest"),
        "window learn" => Some("learn"),
        "window stat" => Some("stat"),
        "window barber" => Some("barber"),
        "window chest" => Some("chest"),
        "window memo" => Some("memo"),
        "window dialog" => Some("dialog"),
        "window report" => Some("report"),
        "window guild" => Some("guild"),
        "window inn" => Some("inn"),
        "window law" => Some("law"),
        "window locker" => Some("locker"),
        "window shop" => Some("shop"),
        "window crafter" => Some("crafter"),
        "window jukebox" => Some("jukebox"),
        "window musician" => Some("musician"),
        "window bank" => Some("bank"),
        "window book" => Some("book"),
        "window paperdoll" => Some("paperdoll"),
        "window captcha" => Some("captcha"),
        "window visual document" => Some("visual-doc"),
        "window hotkeys" => Some("hotkeys"),
        "window trade" => Some("trade"),
        "window message board" => Some("message-board"),
        "window social" => Some("social"),
        "message box small" => Some("message-box"),
        "message box large" => Some("large-message-box"),
        "input box" => Some("input-box"),
        "input form" => Some("input-form"),
        "amount box" => Some("amount-box"),
        "player popup menu" => Some("player-menu"),
        "item tooltip" => Some("inventory-tooltip"),
        "spell tooltip" => Some("spell-tooltip"),
        "drag" => Some("drag"),
        _ => None,
    }
}

fn recording_queries(
    reference_dir: &std::path::Path,
    expected: usize,
) -> BTreeSet<(String, String)> {
    let index_text = fs::read_to_string(reference_dir.join("index.json"))
        .unwrap_or_else(|error| panic!("reading {}: {error}", reference_dir.display()));
    let entries: Value = serde_json::from_str(&index_text).expect("reference index JSON");
    let entries = entries.as_array().expect("reference index array");
    assert_eq!(entries.len(), expected, "recording capture count");
    let mut queries = BTreeSet::new();
    for entry in entries {
        let reference_screen = entry["screen"].as_str().expect("reference screen");
        let state = entry["state"].as_str().expect("reference state");
        let screen_key = reference_screen_for(reference_screen, state)
            .unwrap_or_else(|| panic!("unmapped reference screen {reference_screen}/{state}"));
        let preview = if reference_screen == "main screen" && state == "minimap" {
            "minimap-full"
        } else {
            state
        };
        queries.insert((screen_key.to_owned(), preview.to_owned()));
    }
    queries
}

fn any_size_window_data() -> GuiData {
    use eostudio_core::gui::{ElementKind, Preview, Screen, ScreenKind, SpriteDef, Transparent};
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
    let template = data
        .screens
        .values()
        .flat_map(|screen| screen.elements.iter())
        .find(|element| element.kind == ElementKind::Image)
        .expect("image element template")
        .clone();
    let mut elements = Vec::new();
    for (id, x, y, width, height) in [
        ("any-size-200", 10, 10, 200, 120),
        ("any-size-340", 20, 20, 340, 220),
        ("any-size-560", 30, 30, 560, 360),
    ] {
        let mut element = template.clone();
        element.id = id.to_owned();
        element.name = "Any Size Window".to_owned();
        element.parent = None;
        element.rect = [x, y, width, height];
        element.sprite = Some("any-size-window".to_owned());
        element.state = None;
        element.frame = None;
        element.sprite_value = None;
        element.alpha = None;
        element.alpha_value = None;
        element.width = None;
        element.height = None;
        element.grow = false;
        element.when = Vec::new();
        element.cases = Vec::new();
        element.hidden = false;
        element.in_front = false;
        element.shift = Vec::new();
        element.clip = None;
        element.follow = None;
        element.tile = false;
        elements.push(element);
    }
    let screen = Screen {
        key: "any-size-window".to_owned(),
        name: "Any Size Window".to_owned(),
        kind: ScreenKind::Window,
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
        elements,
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
    data.screens.insert("any-size-window".to_owned(), screen);
    data
}

fn check_runtime_for(data: &GuiData, label: &str) -> usize {
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options)
        .expect("export built-in data");
    let dir = temp_dir(&format!("runtime-{label}"));
    let write = |relative: &str, bytes: &[u8]| {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create folder");
        }
        fs::write(&path, bytes).expect("write temp file");
    };
    for (path, bytes) in &rendered.files {
        write(path, bytes);
    }
    let script = r#"
const fs = require("fs");
const viewer = require(process.argv[2]);
const data = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
const game = viewer.createGame(data);
function assert(condition, message) {
  if (!condition) throw new Error(message);
}
function pictureSignature(item) {
  if (item.kind === "sprite") {
    return `sprite:${item.file}:${item.graphic}:${item.sprite_key}:${item.src.join(",")}:${item.x},${item.y}`;
  }
  if (item.kind === "graphic") {
    return `graphic:${item.key}:${JSON.stringify(item.value)}:${item.rect.join(",")}:${item.x},${item.y}`;
  }
  if (item.kind === "figure") {
    return `figure:${item.element}:${JSON.stringify(item.value)}:${item.rect}`;
  }
  return null;
}
function clickElement(id, options) {
  const opts = options || {};
  const hits = game.evaluateWithHits().hits.filter((hit) =>
    hit.element === id &&
    (!opts.screen || hit.screen === opts.screen) &&
    (opts.part === undefined || hit.part === opts.part) &&
    (opts.action === undefined || hit.action === opts.action));
  const hit = hits[hits.length - 1];
  assert(hit, `no click area for ${id} ${JSON.stringify(opts)}`);
  const rect = hit.rect;
  const x = rect[0] + Math.trunc(rect[2] / 2);
  const y = rect[1] + Math.trunc(rect[3] / 2);
  const area = game.clickAt(x, y);
  assert(area, `click missed ${id} at ${x},${y}`);
  return area;
}
assert(viewer.fitZoom(1280, 960) === 2, "2x fits at 1280x960");
assert(viewer.fitZoom(1279, 960) === 1, "2x does not fit at 1279 wide");
assert(viewer.fitZoom(1280, 959) === 1, "2x does not fit at 959 high");
assert(viewer.fitZoom(1050, 720) === 1, "1280x800 page starts at 1x");
assert(viewer.fitZoom(1670, 1000) === 2, "1920x1080 page starts at 2x");
const keys = Object.keys(data.screens).sort();
for (const key of keys) {
  game.startGame(key);
  const items = game.evaluate();
  assert(items.length > 0, `screen ${key} draws an empty list`);
  const screen = data.screens[key];
  const preview = screen.previews &&
    (screen.previews.find((candidate) => candidate.main) || screen.previews[0]);
  if (preview) {
    const state = viewer.forPreview(data, key, {
      name: preview.name,
      main: preview.main,
      open: preview.open || [],
      values: preview.values || {},
    });
    const expected = viewer.evaluate(data, state);
    const got = new Set(items.map(pictureSignature).filter(Boolean));
    for (const signature of new Set(expected.map(pictureSignature).filter(Boolean))) {
      assert(got.has(signature), `screen ${key} is missing picture ${signature}`);
    }
    assert(screen.sample, `screen ${key} has no sample`);
    assert(screen.sample.preview === preview.name,
      `screen ${key} sample preview is ${screen.sample.preview}, expected ${preview.name}`);
    for (const openKey of screen.sample.open || []) {
      assert(state.open.includes(openKey),
        `screen ${key} sample open lacks ${openKey}`);
    }
    if (!preview.open || preview.open.length === 0) {
      for (const behind of screen.behind || []) {
        if (data.screens[behind]) {
          assert(state.open.includes(behind),
            `screen ${key} preview open lacks behind ${behind}`);
        }
      }
    }
  } else {
    assert(screen.sample && screen.sample.preview === null,
      `screen ${key} without previews should have a null sample preview`);
  }
}
assert(data.screens["panel-inventory"].sample.preview === "sample",
  "inventory sample should be the sample preview");
assert(data.screens["character-select"].sample.preview === "sample",
  "character select sample should be the three character preview");
assert(data.screens["shop"].sample.preview === "sample",
  "shop sample should be the sample preview");
// Click-through: main menu -> Play -> login -> character select -> game screen.
game.startGame("main-menu");
assert(game.state.open.includes("main-menu"), "main menu should start open");
let area = clickElement("play", { screen: "main-menu" });
assert(area.action === "menu.play", `Play action is ${area.action}`);
assert(game.state.open.includes("login") && !game.state.open.includes("main-menu"),
  "Play should open login and close the main menu");
area = clickElement("log-in", { screen: "login" });
assert(area.action === "menu.login" && game.lastActionKey === "menu.login",
  "Log In should run menu.login");
// A login reply is server state, not an action effect: the app opens the
// character select screen when the server accepts the account.
game.openScreen("character-select");
game.closeScreen("login");
area = clickElement("login-1", { screen: "character-select" });
assert(area.action === "menu.login-character-1" &&
  game.lastActionKey === "menu.login-character-1", "character login action");
// The server's character reply enters the game screen.
game.startGame("main");
for (const key of ["main", "hud", "bottom-hud", "panel-chat"]) {
  assert(game.state.open.includes(key), `game screen surroundings lack ${key}`);
}
area = clickElement("tab-inventory", { screen: "bottom-hud" });
assert(area.action === "ui.open-inventory" && game.lastActionKey === "ui.open-inventory",
  "inventory tab action");
assert(game.state.open.includes("panel-inventory"), "inventory panel should be open");
assert(!game.state.open.includes("panel-chat"), "inventory should replace chat");
// Shop opens on its main buy preview -> scroll -> Back -> Buy -> Back -> Close.
game.jumpToScreen("shop");
assert(game.state.values["shop.page"] === "buy", "shop should open on its buy page");
assert(game.state.open.includes("shop") && game.state.open.includes("main"),
  "shop should open over the game screen");
area = clickElement("scrollbar", { screen: "shop", part: "down" });
assert(area.action === "shop.scroll-down" && game.lastActionKey === "shop.scroll-down",
  "scroll down should run its action");
area = clickElement("back", { screen: "shop" });
assert(area.action === "shop.back" && game.state.values["shop.page"] === "menu",
  "Back should return to the shop menu");
area = clickElement("menu-buy-row", { screen: "shop" });
assert(area.action === "shop.show-buy" && game.state.values["shop.page"] === "buy",
  "Buy should open the buy page");
area = clickElement("back", { screen: "shop" });
assert(area.action === "shop.back" && game.state.values["shop.page"] === "menu",
  "Back should return to the shop menu again");
area = clickElement("close-menu", { screen: "shop" });
assert(area.action === "shop.close" && !game.state.open.includes("shop"),
  "Close should close the shop");
assert(game.state.open.includes("main") && game.state.open.includes("hud") &&
  game.state.open.includes("bottom-hud"), "game screen should stay open after closing shop");
assert(game.evaluate().length > 0, "draw list should stay non-empty after closing shop");
console.log(`${keys.length} screens and click-through ok`);
"#;
    let script_path = dir.join("runtime.js");
    fs::write(&script_path, script).expect("write node script");
    let output = Command::new("node")
        .arg(&script_path)
        .arg(dir.join("example/viewer.js"))
        .arg(dir.join("gui.json"))
        .output()
        .expect("run node");
    assert!(
        output.status.success(),
        "node runtime failed for {label}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    println!("{label}: {stdout}");
    let _ = fs::remove_dir_all(&dir);
    rendered.screens
}

fn check_main_looks_do_not_draw_keys(data: &GuiData, label: &str) -> usize {
    let options = GuiExportOptions {
        format: GuiExportFormat::Json,
        include_previews: true,
        ..GuiExportOptions::default()
    };
    let rendered = render_gui_export(data, &BTreeMap::new(), &SpriteImages::new(), &options)
        .expect("export built-in data");
    let dir = temp_dir(&format!("keys-{label}"));
    fs::write(dir.join("gui.json"), &rendered.files["gui.json"]).expect("write gui.json");
    let script = r#"
const fs = require("fs");
const viewer = require(process.argv[2]);
const data = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
const keys = new Set();
for (const key of Object.keys(data.screens)) keys.add(key);
for (const key of Object.keys(data.values)) keys.add(key);
for (const screen of Object.values(data.screens)) {
  for (const element of screen.elements || []) {
    keys.add(element.id);
    if (element.special) keys.add(element.special);
    for (const key of Object.keys(element.settings || {})) keys.add(key);
  }
}
const bad = [];
let looks = 0;
for (const [screenKey, screen] of Object.entries(data.screens)) {
  const previews = screen.previews || [];
  const preview = previews.find((candidate) => candidate.main) || previews[0];
  if (!preview) continue;
  looks++;
  for (const item of viewer.evaluatePreview(data, screenKey, preview)) {
    // Value text is real content (for example a credit heading that happens
    // to share a word with an element id); a raw key placeholder is fixed text.
    if (item.kind === "text" && item.content !== true && keys.has(item.text)) {
      bad.push(`${screenKey}/${preview.name}: ${item.element} draws ${JSON.stringify(item.text)}`);
    }
  }
}
console.log(JSON.stringify({ looks, bad }));
"#;
    let script_path = dir.join("keys.js");
    fs::write(&script_path, script).expect("write node script");
    let output = Command::new("node")
        .arg(&script_path)
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/gui_export/viewer.js"))
        .arg(dir.join("gui.json"))
        .output()
        .expect("run node");
    assert!(
        output.status.success(),
        "node key check failed for {label}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).expect("key report JSON");
    let looks = report["looks"].as_u64().expect("looks count") as usize;
    let bad = report["bad"].as_array().expect("bad list");
    let _ = fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{label}: main looks draw raw keys: {bad:?}");
    assert!(looks > 0, "{label}: no main looks checked");
    looks
}

#[test]
fn viewer_jumps_every_screen_and_clicks_through_the_interface() {
    let Some(testdata) = eostudio_testdata::path() else {
        println!("skipping GUI viewer runtime test: test data is missing");
        return;
    };
    if !testdata.join("client-0.3.29k").is_dir() || !node_available() {
        println!("skipping GUI viewer runtime test: client or node is missing");
        return;
    }
    assert_eq!(check_runtime_for(builtin(), "0.3.29K"), 70);
    assert_eq!(
        check_runtime_for(builtin_for_preset("0.0.28"), "0.0.28"),
        59
    );
}

#[test]
fn viewer_draw_list_matches_core_evaluation_for_every_preview() {
    let Some(testdata) = eostudio_testdata::path() else {
        println!("skipping GUI viewer comparison: test data is missing");
        return;
    };
    if !testdata.join("client-0.3.29k").is_dir() {
        println!("skipping GUI viewer comparison: client-0.3.29k is missing");
        return;
    }
    if !node_available() {
        println!("skipping GUI viewer comparison: node is not installed");
        return;
    }
    let current = compare_viewer_for(builtin(), "0.3.29K");
    let older = compare_viewer_for(builtin_for_preset("0.0.28"), "0.0.28");
    assert_eq!(current, 492, "0.3.29K preview count");
    assert_eq!(older, 498, "0.0.28 preview count");
}

#[test]
fn viewer_main_looks_do_not_draw_element_screen_value_or_special_keys() {
    let Some(testdata) = eostudio_testdata::path() else {
        println!("skipping GUI viewer key test: test data is missing");
        return;
    };
    if !testdata.join("client-0.3.29k").is_dir() || !node_available() {
        println!("skipping GUI viewer key test: client or node is missing");
        return;
    }
    assert_eq!(check_main_looks_do_not_draw_keys(builtin(), "0.3.29K"), 70);
    assert_eq!(
        check_main_looks_do_not_draw_keys(builtin_for_preset("0.0.28"), "0.0.28"),
        59
    );
}

#[test]
fn viewer_matches_core_for_every_recorded_capture() {
    let Some(testdata) = eostudio_testdata::path() else {
        println!("skipping GUI viewer capture comparison: test data is missing");
        return;
    };
    if !testdata.join("client-0.3.29k").is_dir() || !node_available() {
        println!("skipping GUI viewer capture comparison: client or node is missing");
        return;
    }
    let parent = testdata.parent().expect("testdata has a parent");
    for (label, data, folder, expected) in [
        ("0.3.29K", builtin(), parent.join("gui-reference"), 469usize),
        (
            "0.0.28",
            builtin_for_preset("0.0.28"),
            parent.join("gui-reference-0.0.28"),
            405usize,
        ),
    ] {
        let queries = recording_queries(&folder, expected);
        assert_eq!(
            queries.len(),
            expected,
            "{label}: every capture maps to one preview"
        );
        let checked = compare_viewer_queries(data, &format!("capture-{label}"), Some(&queries));
        assert_eq!(checked, expected, "{label}: compared capture count");
    }
}

#[test]
fn viewer_draw_lists_match_core_for_any_size_window_at_three_sizes() {
    if !node_available() {
        println!("skipping Any Size Window viewer test: node is not installed");
        return;
    }
    let data = any_size_window_data();
    let queries: BTreeSet<(String, String)> = [("any-size-window".to_owned(), "main".to_owned())]
        .into_iter()
        .collect();
    assert_eq!(
        compare_viewer_queries(&data, "any-size-window", Some(&queries)),
        1
    );
    let screen = &data.screens["any-size-window"];
    let state = GuiState::for_preview(&data, "any-size-window", &screen.previews[0]);
    let items = evaluate(&data, &state);
    let sprites: Vec<&eostudio_core::gui::DrawSprite> = items
        .iter()
        .filter_map(|item| match &item.kind {
            DrawKind::Sprite(sprite) => Some(sprite),
            _ => None,
        })
        .collect();
    assert_eq!(sprites.len(), 3, "one sprite operation per window");
    for (sprite, (width, height)) in sprites.iter().zip([(200, 120), (340, 220), (560, 360)]) {
        assert_eq!(sprite.slices, Some([8, 5, 7, 4]));
        assert_eq!((sprite.width, sprite.height), (width, height));
        assert_eq!(sprite.src, [0, 0, 30, 20]);
    }
}
