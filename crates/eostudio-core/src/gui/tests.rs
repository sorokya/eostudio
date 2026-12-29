use super::parse::*;
use super::run::{Contents, GuiRun};
use super::write::*;
use std::collections::BTreeMap;

use super::*;

#[test]
fn parts_file_round_trips_and_validates_its_elements() {
    let source = r##"
[[part]]
key = "custom.card"
name = "Card"
group = "Project Parts"
width = 120
height = 40

[[part.element]]
id = "card-title"
name = "Card title"
kind = "label"
rect = [6, 4, 108, 14]
text = "Card"
style = "dialog"
"##;
    let parsed = parse_parts("gui/parts.toml", source).expect("parts parse");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].key, "custom.card");
    assert_eq!(parsed[0].elements[0].id, "card-title");
    let written = write_parts(&parsed);
    assert!(written.contains("[[part.element]]"), "{written}");
    assert_eq!(parse_parts("gui/parts.toml", &written).unwrap(), parsed);
    assert_eq!(
        write_parts(&parse_parts("gui/parts.toml", &written).unwrap()),
        written
    );
}

#[test]
fn list_tiled_cell_picture_round_trips() {
    let source = r##"
key = "demo"
name = "Demo"
kind = "screen"
rect = [0, 0, 320, 200]
layer = 10

[[element]]
id = "grid"
name = "Item Slot Grid"
kind = "list"
rect = [0, 0, 156, 104]
source = "inventory.items"
rows = 4
columns = 6
cell = [26, 26]
flow = "inventory"
sprite = "iface.slot-highlight-1"
tile = true
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).expect("list parses");
    let grid = &screen.elements[0];
    assert_eq!(grid.sprite.as_deref(), Some("iface.slot-highlight-1"));
    assert!(grid.tile);
    let text = write_screen(&screen);
    assert!(
        text.contains("sprite = \"iface.slot-highlight-1\""),
        "{text}"
    );
    assert!(text.contains("tile = true"), "{text}");
    assert_eq!(
        parse_screen("gui/screens/demo.toml", &text).unwrap(),
        screen
    );
    assert_eq!(
        write_screen(&parse_screen("gui/screens/demo.toml", &text).unwrap()),
        text
    );
}

#[test]
fn sprite_nine_part_slices_parse_and_round_trip() {
    let source = r##"
[[sprite]]
key = "demo.frame"
name = "Demo frame"
file = 2
graphic = 127
rect = [0, 0, 24, 20]
slices = [6, 5, 4, 3]
"##;
    let parsed = parse_sprites("gui/sprites.toml", source).expect("nine-part sprite parses");
    assert_eq!(parsed[0].slices, Some([6, 5, 4, 3]));
    let written = write_sprites(&parsed);
    assert!(written.contains("slices = [6, 5, 4, 3]"), "{written}");
    assert_eq!(parse_sprites("gui/sprites.toml", &written).unwrap(), parsed);
    let table = source.replace(
        "slices = [6, 5, 4, 3]",
        "slices = { left = 6, top = 5, right = 4, bottom = 3 }",
    );
    assert_eq!(
        parse_sprites("gui/sprites.toml", &table).unwrap()[0].slices,
        Some([6, 5, 4, 3])
    );
    let old = source.replace("slices = [6, 5, 4, 3]", "slices = [6, 5, 4]");
    assert!(parse_sprites("gui/sprites.toml", &old).is_err());
}

#[test]
fn values_and_actions_round_trip_details_canonically() {
    let values_source = r##"[[value]]
key = "demo.plain"
name = "Demo Plain"
type = "text"
description = "Plain text shown to people."

[[value]]
key = "demo.value"
name = "Demo Value"
type = "number"
description = "A readable sentence."
details = "The exact rule from TMainForm.cpp:12-20."
sample = 7
"##;
    let values = parse_values("gui/values.toml", values_source).expect("values parse");
    assert_eq!(values[0].details, "");
    assert_eq!(
        values[1].details,
        "The exact rule from TMainForm.cpp:12-20."
    );
    let written = write_values(&values);
    assert_eq!(parse_values("gui/values.toml", &written).unwrap(), values);
    assert_eq!(
        write_values(&parse_values("gui/values.toml", &written).unwrap()),
        written
    );

    let actions_source = r##"[[action]]
key = "demo.close"
name = "Close Demo"
description = "Closes the demo screen."

[[action]]
key = "demo.open"
name = "Open Demo"
description = "Opens the demo screen."
details = "Click region x10..20; plays the click sound."
"##;
    let actions = parse_actions("gui/actions.toml", actions_source).expect("actions parse");
    assert_eq!(actions[0].details, "");
    assert_eq!(
        actions[1].details,
        "Click region x10..20; plays the click sound."
    );
    let written = write_actions(&actions);
    assert_eq!(
        parse_actions("gui/actions.toml", &written).unwrap(),
        actions
    );
    assert_eq!(
        write_actions(&parse_actions("gui/actions.toml", &written).unwrap()),
        written
    );
}

#[test]
fn theme_round_trips_canonically() {
    let source = r##"
[colors]
dialog = "#c8c8c8"
[styles.dialog]
face = "MS Sans Serif"
size = 8
color = "dialog"
underline = true
bold = true
"##;
    let theme = parse_theme("gui/theme.toml", source).expect("theme parses");
    let text = write_theme(&theme);
    assert_eq!(parse_theme("gui/theme.toml", &text).unwrap(), theme);
    assert_eq!(
        write_theme(&parse_theme("gui/theme.toml", &text).unwrap()),
        text
    );
}

#[test]
fn unknown_element_field_names_file_element_and_field() {
    let source = r##"
key = "demo"
name = "Demo"
kind = "screen"
rect = [0, 0, 640, 480]
layer = 100

[[element]]
id = "ok"
name = "OK"
kind = "button"
rect = [1, 2, 90, 28]
sprite = "button.ok"
colr = "#ffffff"
"##;
    let error = parse_screen("gui/screens/demo.toml", source).expect_err("unknown field fails");
    assert_eq!(error.file, "gui/screens/demo.toml");
    assert!(error.context.contains("ok"), "{}", error.context);
    assert!(error.message.contains("colr"), "{}", error.message);
}

#[test]
fn screen_with_cases_round_trips() {
    let source = r##"
key = "demo"
name = "Demo"
kind = "popup"
rect = [10, 20, 200, 100]
layer = 50
pages = ["a", "b"]

[[element]]
id = "ok"
name = "OK"
kind = "button"
rect = [1, 2, 90, 28]
sprite = "button.ok"
action = "demo.close"
when = [{ value = "demo.page", is = "a" }]
[[element.case]]
when = [{ value = "demo.page", is = "b" }]
sprite = "button.cancel"
action = "demo.cancel"

[[preview]]
name = "second"
main = true
hover = "ok"
open = ["background"]
[preview.values]
"demo.page" = "b"
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).expect("screen parses");
    let text = write_screen(&screen);
    assert_eq!(
        parse_screen("gui/screens/demo.toml", &text).unwrap(),
        screen
    );
    assert_eq!(
        write_screen(&parse_screen("gui/screens/demo.toml", &text).unwrap()),
        text
    );
}

#[test]
fn builtin_data_parses() {
    match builtin_result() {
        Ok(data) => {
            assert!(data.screens.len() >= 34);
            assert!(data.sprites.len() > 1000);
            assert!(data.values.len() > 200);
            assert!(data.actions.len() > 100);
            assert!(!data.texts.is_empty());
            assert!(!data.sounds.is_empty());
        }
        Err(error) => panic!("built-in GUI data failed: {error}"),
    }
}

#[test]
fn behind_round_trips_and_supplies_preview_surroundings() {
    let source = r##"
key = "demo"
name = "Demo"
kind = "window"
rect = [10, 10, 100, 100]
layer = 50
behind = ["main", "hud"]

[[preview]]
name = "plain"
[preview.values]
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).expect("screen parses");
    assert_eq!(screen.behind, vec!["main".to_owned(), "hud".to_owned()]);
    let text = write_screen(&screen);
    assert_eq!(
        parse_screen("gui/screens/demo.toml", &text).unwrap(),
        screen,
        "{text}"
    );
    assert_eq!(
        write_screen(&parse_screen("gui/screens/demo.toml", &text).unwrap()),
        text
    );

    let data = builtin();
    assert_eq!(
        data.screen_with_behind("shop"),
        vec![
            "main".to_owned(),
            "hud".to_owned(),
            "bottom-hud".to_owned(),
            "panel-chat".to_owned(),
            "shop".to_owned(),
        ]
    );
    let shop = data.screens.get("shop").expect("shop");
    let preview = shop
        .previews
        .iter()
        .find(|preview| preview.main)
        .expect("main shop preview");
    let mut open_preview = preview.clone();
    open_preview.open.clear();
    let state = GuiState::for_preview(data, "shop", &open_preview);
    assert_eq!(state.open_screens, data.screen_with_behind("shop"));

    let mut contents = Contents::samples(data);
    contents.open_with_behind(data, "shop");
    assert_eq!(contents.open, data.screen_with_behind("shop"));
}

#[test]
fn checks_report_bad_behind_entries() {
    let mut data = builtin().clone();
    let shop = data.screens.get_mut("shop").expect("shop");
    shop.behind = vec![
        "shop".to_owned(),
        "nowhere".to_owned(),
        "main".to_owned(),
        "main".to_owned(),
    ];
    shop.closes = vec!["missing-close".to_owned()];
    shop.previews
        .first_mut()
        .expect("shop preview")
        .open
        .push("missing-open".to_owned());
    let findings = check(&data, None);
    let kinds: Vec<(&str, &str)> = findings
        .iter()
        .filter(|finding| finding.screen.as_deref() == Some("shop"))
        .map(|finding| (finding.screen.as_deref().unwrap_or(""), finding.kind))
        .collect();
    assert!(kinds.contains(&("shop", "behind-self")));
    assert!(kinds.contains(&("shop", "missing-screen")));
    assert!(kinds.contains(&("shop", "doubled-behind")));
    let messages: Vec<&str> = findings
        .iter()
        .filter(|finding| finding.screen.as_deref() == Some("shop"))
        .map(|finding| finding.message.as_str())
        .collect();
    assert!(
        messages
            .iter()
            .any(|message| message.contains("missing-close"))
    );
    assert!(
        messages
            .iter()
            .any(|message| message.contains("missing-open"))
    );
}

#[test]
fn in_front_elements_draw_above_later_screens() {
    let data = builtin();
    let screen = data
        .screens
        .get("inventory-tooltip")
        .expect("tooltip screen");
    let preview = screen
        .previews
        .iter()
        .find(|preview| preview.name == "flip-edge")
        .expect("flip-edge preview");
    let state = GuiState::for_preview(data, "inventory-tooltip", preview);
    let items = evaluate(data, &state);
    let frame = items
        .iter()
        .position(|item| item.element == "frame")
        .expect("tooltip frame");
    let drop = items
        .iter()
        .position(|item| item.element == "drop-button")
        .expect("drop button");
    let junk = items
        .iter()
        .position(|item| item.element == "junk-button")
        .expect("junk button");
    assert!(drop > frame && junk > frame);
}

#[test]
fn every_builtin_file_round_trips() {
    for (path, text) in super::builtin::builtin_sources() {
        let file = format!("gui/{path}");
        let written = if path.starts_with("screens/") {
            let parsed = parse_screen(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_screen(&parsed);
            assert_eq!(parse_screen(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path.starts_with("theme") {
            let parsed = parse_theme(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_theme(&parsed);
            assert_eq!(parse_theme(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path.starts_with("sprites") {
            let parsed = parse_sprites(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_sprites(&parsed);
            assert_eq!(parse_sprites(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path.starts_with("values") {
            let parsed = parse_values(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_values(&parsed);
            assert_eq!(parse_values(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path.starts_with("actions") {
            let parsed = parse_actions(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_actions(&parsed);
            assert_eq!(parse_actions(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path == "messages.toml" {
            let parsed = parse_messages(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_messages(&parsed);
            assert_eq!(parse_messages(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path == "texts.toml" {
            let parsed = parse_texts(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_texts(&parsed);
            assert_eq!(parse_texts(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path == "sounds.toml" {
            let parsed = parse_sounds(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_sounds(&parsed);
            assert_eq!(parse_sounds(&file, &written).unwrap(), parsed, "{file}");
            written
        } else if path.starts_with("effects") {
            let parsed = parse_effects(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_effects(&parsed);
            assert_eq!(parse_effects(&file, &written).unwrap(), parsed, "{file}");
            written
        } else {
            continue;
        };
        assert_eq!(written, text, "{file} is not canonical");
    }
}

fn state_with_main_menu() -> GuiState {
    let data = builtin();
    let mut state = GuiState::new(data);
    state.open("main-menu");
    state
}

#[test]
fn main_menu_evaluates_and_hits_buttons() {
    let data = builtin();
    let mut state = state_with_main_menu();
    state.values.insert(
        "menu.version_line".to_owned(),
        GuiValue::Text("0.3.29V -h: 127.0.0.1".to_owned()),
    );
    let items = evaluate(data, &state);
    assert!(items.iter().any(|item| matches!(&item.kind, DrawKind::Sprite(sprite) if sprite.sprite_key == "menu.background-130")));
    assert!(items.iter().any(
        |item| matches!(&item.kind, DrawKind::Text(text) if text.text == "0.3.29V -h: 127.0.0.1")
    ));
    // Inclusive click bounds of the Create Account button: [30, 280, 181, 41].
    for (x, y) in [(30, 280), (210, 319), (30, 319), (210, 280)] {
        let hit = hit_test(data, &state, x, y).expect("inside");
        assert_eq!(
            hit.action.as_deref(),
            Some("menu.create-account"),
            "{x},{y}"
        );
    }
    // The click areas of neighbouring main-menu buttons overlap on the boundary row;
    // the later drawn Play button is the topmost hit there (Sys_mouse.cpp:4531-4532).
    assert_eq!(
        hit_test(data, &state, 210, 320).unwrap().action.as_deref(),
        Some("menu.play")
    );
    for (x, y) in [(29, 280), (211, 280), (30, 279), (30, 321)] {
        let hit = hit_test(data, &state, x, y);
        assert_ne!(
            hit.and_then(|hit| hit.action).as_deref(),
            Some("menu.create-account"),
            "{x},{y}"
        );
    }
    // Hovering changes the button sprite state.
    state.hovered = Some("play".to_owned());
    let items = evaluate(data, &state);
    let play = items
        .iter()
        .find(|item| item.element == "play")
        .expect("play button drawn");
    match &play.kind {
        DrawKind::Sprite(sprite) => assert_eq!(sprite.state.as_deref(), Some("hover")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn template_renders_values_filters_texts_and_braces() {
    let parts =
        super::template::parse_template("Hello {name|upper} {text:game.Hello} {{x}} {missing}")
            .unwrap();
    let mut values = std::collections::BTreeMap::new();
    values.insert("name".to_owned(), GuiValue::Text("alex".to_owned()));
    let mut texts = std::collections::BTreeMap::new();
    texts.insert("game.Hello".to_owned(), "world".to_owned());
    let rendered = super::template::render_parts(&parts, |key| values.get(key).cloned(), &texts);
    assert_eq!(rendered, "Hello ALEX world {x} ");
    assert!(super::template::parse_template("{bad|nope}").is_err());
    assert!(super::template::parse_template("{open").is_err());
    assert_eq!(
        super::template::render_parts(
            &super::template::parse_template("{v|capitalize}").unwrap(),
            |_| Some(GuiValue::Text("hello".to_owned())),
            &texts
        ),
        "Hello"
    );
}

#[test]
fn scrollbar_thumb_matches_shop_and_text_window_numbers() {
    // Ctrl_shop.cpp:613-616,627-630: travel 152 over (items - 5) rows.
    assert_eq!(scrollbar_thumb_offset(152, 5, 5, 3), 0);
    assert_eq!(scrollbar_thumb_offset(152, 6, 5, 1), 152);
    assert_eq!(scrollbar_thumb_offset(152, 10, 5, 3), 91);
    // Ctrl_menu.cpp:584-608: travel 72 over (lines - 7) lines.
    assert_eq!(scrollbar_thumb_offset(72, 22, 7, 8), 38);
    assert_eq!(scrollbar_thumb_offset(72, 4, 7, 0), 0);
}

#[test]
fn evaluate_hit_rectangles_include_the_element_place_without_hit() {
    let data = builtin();
    let preview = data.screens["bank"]
        .previews
        .iter()
        .find(|preview| preview.name == "balance")
        .expect("bank balance preview");
    let state = GuiState::for_preview(data, "bank", preview);
    let evaluation = super::eval::evaluate_with_hits(data, &state);
    let deposit = evaluation
        .hits
        .iter()
        .find(|hit| hit.element == "deposit-row")
        .expect("deposit row hit area");
    // bank screen rect [185, 35] plus the element's own rect [18, 51, 234, 38].
    assert_eq!(deposit.rect, [203, 86, 234, 38]);
    let hit = hit_test(data, &state, 203 + 10, 86 + 10).expect("inside deposit row");
    assert_eq!(hit.element, "deposit-row");
}

#[test]
fn list_rows_expand_and_hit_test_returns_entry() {
    let data = builtin();
    let mut state = GuiState::new(data);
    state.open("shop");
    state
        .values
        .insert("shop.page".to_owned(), GuiValue::Text("buy".to_owned()));
    let rows = vec![
        GuiValue::Map(
            [
                ("item.name".to_owned(), GuiValue::Text("apple".to_owned())),
                ("item.price".to_owned(), GuiValue::Number(5)),
                ("item.type".to_owned(), GuiValue::Number(1)),
            ]
            .into_iter()
            .collect(),
        ),
        GuiValue::Map(
            [
                ("item.name".to_owned(), GuiValue::Text("sword".to_owned())),
                ("item.price".to_owned(), GuiValue::Number(120)),
                ("item.type".to_owned(), GuiValue::Number(1)),
            ]
            .into_iter()
            .collect(),
        ),
    ];
    state
        .values
        .insert("shop.items".to_owned(), GuiValue::List(rows));
    state.values.insert(
        "message.item_title".to_owned(),
        GuiValue::Text("Sword".to_owned()),
    );
    state.values.insert(
        "message.shop_price_part".to_owned(),
        GuiValue::Text(", 120 gold".to_owned()),
    );
    state
        .texts
        .insert("game.Information".to_owned(), "Information".to_owned());
    let items = evaluate(data, &state);
    let names: Vec<String> = items
        .iter()
        .filter_map(|item| match &item.kind {
            DrawKind::Text(text) if item.element == "item-name" => Some(text.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["Apple", "Sword"]);
    assert!(
        items
            .iter()
            .any(|item| item.element == "item-name" && item.list_entry == Some(1))
    );
    // Shop window is at (49, 13); list items start at (18, 50), row height 37.
    let hit = hit_test(data, &state, 49 + 18 + 80, 13 + 50 + 37 + 10).expect("row hit");
    assert_eq!(hit.element, "items");
    assert_eq!(hit.list_entry, Some(1));
    assert_eq!(hit.action.as_deref(), Some("shop.pick"));
    assert_eq!(
        hit.status_message.as_deref(),
        Some("[ Information ] Sword, 120 gold")
    );
}

#[test]
fn conditions_compare_values_and_test_elements() {
    let data = builtin();
    let mut state = GuiState::new(data);
    state.open("amount-box");
    // Kind 2 shows the junk title and prompt.
    state
        .values
        .insert("game.amount_box_kind".to_owned(), GuiValue::Number(2));
    state
        .texts
        .insert("game.58".to_owned(), "Junk it?".to_owned());
    let items = evaluate(data, &state);
    assert!(items.iter().any(|item| item.element == "title"));
    assert!(items.iter().any(|item| matches!(&item.kind, DrawKind::Text(t) if item.element == "prompt" && t.text == "Junk it?")));
    // Unknown kind hides title and prompt (fails the any/when guard).
    state
        .values
        .insert("game.amount_box_kind".to_owned(), GuiValue::Number(99));
    let items = evaluate(data, &state);
    assert!(!items.iter().any(|item| item.element == "title"));
    assert!(!items.iter().any(|item| item.element == "prompt"));
}

#[test]
fn preview_state_sets_hover_and_open_screens() {
    let data = builtin();
    let screen = data.screens.get("main-menu").unwrap();
    let preview = Preview {
        main: true,
        name: "hover".to_owned(),
        hover: Some("credits".to_owned()),
        hovers: vec!["credits".to_owned()],
        pressed: None,
        focused: None,
        open: Vec::new(),
        values: [(
            "menu.background".to_owned(),
            GuiValue::Text("menu.background-134".to_owned()),
        )]
        .into_iter()
        .collect(),
    };
    let state = GuiState::for_preview(data, "main-menu", &preview);
    assert_eq!(state.open_screens, vec!["main-menu"]);
    let _ = screen;
    let items = evaluate(data, &state);
    let credits = items.iter().find(|item| item.element == "credits").unwrap();
    assert!(
        matches!(&credits.kind, DrawKind::Sprite(sprite) if sprite.state.as_deref() == Some("hover"))
    );
    let background = items
        .iter()
        .find(|item| item.element == "background")
        .unwrap();
    assert!(
        matches!(&background.kind, DrawKind::Sprite(sprite) if sprite.sprite_key == "menu.background-134")
    );
}

#[test]
fn edit_looks_round_trip_and_select_their_frame_and_meter() {
    let source = r##"
[colors]
edits = "#000000"

[edit_look.demo]
body = "edit.box"
end = "edit.end"
text_offset = [5, 3]
rounded = { fill = "#a58269", line = "#000000", radius = [4, 4], inner_line = "#7d5521" }
strength = { sprite = "edit.meter", back = "edit.meter-back", fill = "edit.meter-fill", place = [-51, 1], back_place = [-46, -3], fill_place = [-46, -3], alpha = 25, fill_step = 4, words_place = [-27, 2], words = ["weak", "okay", "good", "strong"], colors = ["edits", "edits", "edits", "edits"] }
"##;
    let theme = parse_theme("gui/theme.toml", source).expect("theme parses");
    let look = theme.edit_looks.get("demo").expect("edit look");
    assert_eq!(look.body.as_deref(), Some("edit.box"));
    assert_eq!(look.text_offset, [5, 3]);
    assert_eq!(
        look.rounded.as_ref().map(|rounded| rounded.radius),
        Some([4, 4])
    );
    assert_eq!(
        look.strength.as_ref().map(|strength| strength.words.len()),
        Some(4)
    );
    let text = write_theme(&theme);
    assert_eq!(parse_theme("gui/theme.toml", &text).unwrap(), theme);
    assert_eq!(
        write_theme(&parse_theme("gui/theme.toml", &text).unwrap()),
        text
    );

    let data = builtin();
    let screen = data.screens.get("create-account").expect("create-account");
    let preview = screen
        .previews
        .iter()
        .find(|preview| preview.name == "filled")
        .expect("filled preview");
    let state = GuiState::for_preview(data, "create-account", preview);
    let items = evaluate(data, &state);
    let body = items
        .iter()
        .find(|item| item.element == "account-name" && matches!(&item.kind, DrawKind::Sprite(_)))
        .expect("standard framed edit body");
    assert!(matches!(&body.kind, DrawKind::Sprite(sprite) if sprite.sprite_key == "edit.box"));
    let word = items
        .iter()
        .find(|item| {
            item.element == "password"
                && matches!(&item.kind, DrawKind::Text(text) if text.text == "good")
        })
        .expect("password strength word");
    if let DrawKind::Text(text) = &word.kind {
        assert_eq!(text.color, [0, 0, 0]);
    }

    let data_028 = builtin_for_preset("0.0.28");
    let screen = data_028
        .screens
        .get("create-account")
        .expect("0.0.28 create-account");
    let preview = screen
        .previews
        .iter()
        .find(|preview| preview.name == "empty")
        .expect("empty preview");
    let state = GuiState::for_preview(data_028, "create-account", preview);
    let items = evaluate(data_028, &state);
    assert!(items.iter().any(|item| {
        item.element == "account-name"
            && matches!(&item.kind, DrawKind::Fill(fill) if fill.color == [0xa5, 0x82, 0x69] || fill.color == [0x7d, 0x55, 0x21] || fill.color == [0, 0, 0])
    }));
    assert!(items.iter().all(|item| {
        item.element != "account-name" || !matches!(&item.kind, DrawKind::Sprite(_))
    }));
    assert!(data_028.theme.edit_looks.contains_key("plain"));
    assert!(data_028.theme.edit_looks.contains_key("rounded"));
    assert_eq!(data_028.theme.edit_looks.len(), 3);
    let _ = data.theme.edit_looks.get("plain").expect("plain look");
}

#[test]
fn picture_kinds_round_trip_and_drive_picture_elements() {
    let source = r##"
[picture_kind.demo]
graphic = 25
multiply = 1
add = 100
frames = 2
frame_width = 34
crop = [0, 0, 34, 32]
anchor = [10, 20]
view = [100, 80]
fit = [50, 40]
trim_step = 10
trim_every = 25
trim_steps = 2
"##;
    let theme = parse_theme("gui/theme.toml", source).expect("theme parses");
    let kind = theme.picture_kinds.get("demo").expect("picture kind");
    assert_eq!(kind.graphic, 25);
    assert_eq!((kind.multiply, kind.add), (1, 100));
    assert_eq!((kind.frames, kind.frame_width), (2, Some(34)));
    assert_eq!(kind.crop, Some([0, 0, 34, 32]));
    assert_eq!(kind.anchor, Some([10, 20]));
    assert_eq!(kind.fit, Some([50, 40]));
    let text = write_theme(&theme);
    assert_eq!(parse_theme("gui/theme.toml", &text).unwrap(), theme);
    assert_eq!(
        write_theme(&parse_theme("gui/theme.toml", &text).unwrap()),
        text
    );

    let data = builtin();
    let screen = data.screens.get("memo").expect("memo");
    let preview = screen
        .previews
        .iter()
        .find(|preview| preview.name == "npc-preview")
        .expect("npc preview");
    let state = GuiState::for_preview(data, "memo", preview);
    let items = evaluate(data, &state);
    let npc = items
        .iter()
        .find_map(|item| match &item.kind {
            DrawKind::Graphic(graphic) if item.element == "npc-preview" => Some(graphic),
            _ => None,
        })
        .expect("npc preview graphic");
    assert_eq!(npc.picture.graphic, 21);
    assert_eq!(npc.picture.anchor, Some([108, 55]));
    assert_eq!(npc.picture.fit, Some([200, 88]));
    let item_preview = screen
        .previews
        .iter()
        .find(|preview| preview.name == "item-preview")
        .expect("item preview");
    let state = GuiState::for_preview(data, "memo", item_preview);
    let items = evaluate(data, &state);
    let item_graphic = items
        .iter()
        .find_map(|item| match &item.kind {
            DrawKind::Graphic(graphic) if item.element == "preview" => Some(graphic),
            _ => None,
        })
        .expect("item preview graphic");
    assert_eq!(item_graphic.picture.graphic, 23);
    assert_eq!(item_graphic.picture.anchor, Some([108, 50]));
    assert_eq!(item_graphic.picture.fit, None);
    assert_eq!(data.theme.picture_kinds.len(), 8);
}

#[test]
fn follow_keys_and_wheel_round_trip_and_screens_ignore_wheel() {
    let source = r##"
key = "demo"
name = "Demo"
kind = "window"
rect = [0, 0, 100, 100]
layer = 10
wheel = false
follow = { what = "pointer", keys = [["mouse.x", "mouse.y"], ["drag.x", "drag.y"]], offset = [1, 2], inside = [0, 0, 640, 480] }
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).expect("screen parses");
    assert!(!screen.wheel);
    assert_eq!(screen.follow.as_ref().map(|f| f.keys.len()), Some(2));
    let text = write_screen(&screen);
    assert_eq!(
        parse_screen("gui/screens/demo.toml", &text).unwrap(),
        screen
    );
    assert_eq!(
        write_screen(&parse_screen("gui/screens/demo.toml", &text).unwrap()),
        text
    );

    let data = builtin();
    let no_wheel: Vec<&str> = data
        .screens
        .values()
        .filter(|screen| !screen.wheel)
        .map(|screen| screen.key.as_str())
        .collect();
    assert_eq!(no_wheel.len(), 16);
    assert!(no_wheel.contains(&"trade"));
    assert!(no_wheel.contains(&"main-menu"));
    assert!(data.screens.get("shop").is_some_and(|screen| screen.wheel));
    let drag = data.screens.get("drag").expect("drag");
    assert!(drag.elements.iter().any(|element| {
        element
            .follow
            .as_ref()
            .is_some_and(|follow| follow.keys.len() == 3)
    }));

    // The menu text window has a list but ignores the wheel; the wheel effect on
    // shop scroll is checked in run tests.
    let mut contents = Contents::samples(data);
    contents.open("menu-text-window");
    contents.set("menu-text-window.scroll", 0);
    let mut run = GuiRun::from_builtin(contents);
    run.wheel(300, 200, 1);
    assert_eq!(
        run.value("menu-text-window.scroll"),
        Some(&GuiValue::Number(0))
    );
}

#[test]
fn effect_value_from_keypad_and_type_round_trip() {
    let source = r#"
[[effect]]
action = "menu.pick-skin"
effect = "set"
value = "menu.preview.skin"
value_from = "element.suffix"

[[effect]]
action = "menu.pick-hair-style"
effect = "set"
value = "menu.preview.hair_style"
value_from = "element.suffix"
add = 1
base = "menu.preview.hair_page"
base_multiply = 8
max_from = "menu.preview.hair_style_count"

[[effect]]
action = "menu.password-select"
effect = "keypad"
operation = "select"
value = "menu.password_grid.password_masked"
column = "menu.password_grid.grid_column"
row = "menu.password_grid.grid_row"
max_length = 16

[[effect]]
action = "menu.at-sign"
effect = "type"
element = "email"
text = "@"
"#;
    let parsed = parse_effects("gui/effects.test.toml", source).expect("effects parse");
    assert_eq!(parsed.len(), 4);
    let written = write_effects(&parsed);
    assert_eq!(
        parse_effects("gui/effects.test.toml", &written).unwrap(),
        parsed
    );
    assert_eq!(
        write_effects(&parse_effects("gui/effects.test.toml", &written).unwrap()),
        written
    );

    let data = builtin();
    let mut contents = Contents::samples(data);
    contents.open("account-name-grid");
    contents.set("menu.grid_account.account_name", "Aria");
    let mut run = GuiRun::from_builtin(contents);
    run.script(&["click menu.account-next"]);
    assert_eq!(
        run.value("menu.password_grid.account_name"),
        Some(&GuiValue::Text("Aria".to_owned()))
    );
}

#[test]
fn removed_toml_loader_reads_the_0_0_28_overlay_and_removes_its_keys() {
    let text = include_str!("../../presets/gui-0.0.28/removed.toml");
    let removed = parse_removed("gui-0.0.28/removed.toml", text).expect("removed.toml parses");
    assert!(removed.screens.contains(&"tooltip".to_owned()));
    assert!(removed.screens.contains(&"spell-tooltip".to_owned()));
    assert!(!removed.sprites.is_empty());
    assert!(!removed.values.is_empty());
    let data = builtin_for_preset("0.0.28");
    for key in &removed.screens {
        assert!(
            !data.screens.contains_key(key),
            "screen {key} was not removed"
        );
    }
    for key in &removed.sprites {
        assert!(
            !data.sprites.contains_key(key),
            "sprite {key} was not removed"
        );
    }
    for key in &removed.values {
        assert!(
            !data.values.contains_key(key),
            "value {key} was not removed"
        );
    }
    assert_eq!(removed.screens.len(), 11);
}

#[test]
fn checks_report_missing_picture_kinds() {
    let mut data = builtin().clone();
    let screen = data.screens.get_mut("memo").expect("memo");
    let element = screen
        .elements
        .iter_mut()
        .find(|element| element.id == "preview")
        .expect("preview");
    element.picture_kind = Some("missing".to_owned());
    let findings = check(&data, None);
    assert!(
        findings
            .iter()
            .any(|finding| finding.kind == "missing-picture-kind")
    );
}

#[test]
fn checks_report_missing_edit_looks() {
    let mut data = builtin().clone();
    let screen = data.screens.get_mut("input-box").expect("input-box");
    let edit = screen
        .elements
        .iter_mut()
        .find(|element| element.kind == ElementKind::Edit)
        .expect("edit");
    edit.look = Some("missing".to_owned());
    let findings = check(&data, None);
    assert!(
        findings
            .iter()
            .any(|finding| finding.kind == "missing-edit-look")
    );
    assert_eq!(data.theme.edit_looks.len(), 2);
}

#[test]
fn label_bold_round_trips() {
    let source = r##"
key = "demo"
name = "Demo"
kind = "panel"
rect = [0, 0, 100, 100]
layer = 10

[[element]]
id = "heading"
name = "Heading"
kind = "label"
rect = [2, 2, 80, 12]
text = "{item.text}"
style = "panel-list"
[[element.case]]
when = [{ value = "item.title", is = true }]
bold = true
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).expect("screen parses");
    let label = screen
        .elements
        .iter()
        .find(|element| element.id == "heading")
        .expect("heading element");
    assert_eq!(label.cases[0].fields.bold, Some(true));
    let text = write_screen(&screen);
    assert_eq!(
        parse_screen("gui/screens/demo.toml", &text).unwrap(),
        screen
    );
}

#[test]
fn checks_find_missing_refs_geometry_and_overlaps() {
    let mut data = GuiData::default();
    data.theme.styles.insert(
        "dialog".to_owned(),
        TextStyle {
            name: None,
            face: "MS Sans Serif".to_owned(),
            size: 8,
            color: "#000000".to_owned(),
            underline: false,
            bold: false,
        },
    );
    data.texts.insert(
        "game.Hi".to_owned(),
        TextDef {
            key: "game.Hi".to_owned(),
            table: 1,
            line: 1,
        },
    );
    data.values.insert(
        "demo.list".to_owned(),
        ValueDef {
            key: "demo.list".to_owned(),
            name: "List".to_owned(),
            kind: ValueType::List,
            description: String::new(),
            details: String::new(),
            sample: Some(GuiValue::List(Vec::new())),
            fields: Vec::new(),
            choices: Vec::new(),
        },
    );
    let source = r##"
key = "demo"
name = "Demo"
kind = "screen"
rect = [0, 0, 100, 100]
layer = 100
pages = ["one", "unused"]

[[element]]
id = "a"
name = "A"
kind = "label"
rect = [10, 10, 20, 20]
hit = [60, 60, 20, 20]
action = "missing.action"
hint = "missing.message"
style = "missing.style"
text = "{missing.value} {text:game.Missing}"

[[element]]
id = "b"
name = "B"
kind = "button"
rect = [70, 70, 20, 20]
sprite = "missing.sprite"

[[element]]
id = "b"
name = "B duplicate"
kind = "button"
rect = [70, 70, 20, 20]
sprite = "missing.sprite"

[[element]]
id = "far"
name = "Far"
kind = "button"
rect = [90, 90, 20, 20]
sprite = "missing.sprite"

[[element]]
id = "hitfar"
name = "Far hit"
kind = "area"
rect = [0, 0, 10, 10]
hit = [80, 80, 10, 10]

[[element]]
id = "list"
name = "List"
kind = "list"
rect = [0, 0, 20, 20]
source = "demo.list"
rows = 3
columns = 1
cell = [20, 20]
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).unwrap();
    data.screens.insert("demo".to_owned(), screen);
    let findings = check(&data, None);
    let kinds: std::collections::BTreeSet<&str> =
        findings.iter().map(|finding| finding.kind).collect();
    for kind in [
        "missing-sprite",
        "missing-action",
        "missing-message",
        "missing-style",
        "missing-value",
        "missing-text",
        "doubled-id",
        "hit-far-from-picture",
        "outside-parent",
        "overlapping-click-areas",
        "list-does-not-fit",
        "unreachable-page",
    ] {
        assert!(
            kinds.contains(kind),
            "missing finding kind {kind}: {findings:?}"
        );
    }
    // Cut-out outside the bitmap is reported when the caller supplies sizes.
    let mut sprites = GuiData::default();
    sprites.sprites.insert(
        "cut".to_owned(),
        SpriteDef {
            key: "cut".to_owned(),
            name: "Cut".to_owned(),
            file: 1,
            graphic: 1,
            rect: [0, 0, 20, 20],
            transparent: Transparent::Black,
            states: BTreeMap::from([("hover".to_owned(), [10, 0, 20, 20])]),
            frames: None,
            slices: None,
            accept: Vec::new(),
        },
    );
    let sizes = |_file: u32, _graphic: u32| Some((16, 16));
    let findings = check(&sprites, Some(&sizes));
    assert!(
        findings
            .iter()
            .any(|finding| finding.kind == "cut-out-outside-bitmap")
    );
}

#[test]
fn edits_return_inverses_for_undo() {
    let builtin = builtin();
    let original = builtin.clone();
    let mut data = builtin.clone();

    let run = |data: &mut GuiData, edit: GuiEdit| -> GuiEdit {
        apply_edit(data, builtin, edit).expect("edit applies")
    };

    let inverse = run(
        &mut data,
        GuiEdit::ChangeField {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
            value: ElementField::Text(Some("Hello {menu.version_line}".to_owned())),
        },
    );
    assert_eq!(
        data.screens["main-menu"]
            .elements
            .iter()
            .find(|e| e.id == "version")
            .unwrap()
            .text
            .as_deref(),
        Some("Hello {menu.version_line}")
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::MoveElement {
            screen: "main-menu".to_owned(),
            element: "play".to_owned(),
            dx: 5,
            dy: -3,
        },
    );
    assert_eq!(
        data.screens["main-menu"]
            .elements
            .iter()
            .find(|e| e.id == "play")
            .unwrap()
            .rect,
        [30, 317, 179, 39]
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::ResizeElement {
            screen: "main-menu".to_owned(),
            element: "play".to_owned(),
            rect: [30, 317, 200, 40],
        },
    );
    let _ = run(&mut data, inverse);

    let new_element = parse_screen(
        "gui/screens/main-menu.toml",
        r##"
key = "main-menu"
name = "Main Menu"
kind = "screen"
rect = [0, 0, 640, 480]
layer = 101

[[element]]
id = "extra"
name = "Extra"
kind = "area"
rect = [1, 2, 3, 4]
"##,
    )
    .unwrap()
    .elements
    .remove(0);
    let inverse = run(
        &mut data,
        GuiEdit::AddElement {
            screen: "main-menu".to_owned(),
            index: 1,
            element: new_element,
        },
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::DuplicateElement {
            screen: "main-menu".to_owned(),
            element: "play".to_owned(),
            new_id: "play-copy".to_owned(),
        },
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::ReorderElement {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
            to_index: 0,
        },
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::ReparentElement {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
            parent: Some("background".to_owned()),
        },
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::ResetElement {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
        },
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::ResetFile {
            file: GuiFileKind::Theme,
        },
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::RenameKey {
            kind: RenameKind::Value,
            old: "menu.background".to_owned(),
            new: "menu.backdrop".to_owned(),
        },
    );
    assert!(data.values.contains_key("menu.backdrop"));
    assert!(!data.values.contains_key("menu.background"));
    assert!(
        data.screens["main-menu"]
            .elements
            .iter()
            .any(|element| element.value.as_deref() == Some("menu.backdrop"))
    );
    let _ = run(&mut data, inverse);

    let inverse = run(
        &mut data,
        GuiEdit::RenameKey {
            kind: RenameKind::Action,
            old: "menu.exit".to_owned(),
            new: "menu.quit".to_owned(),
        },
    );
    assert!(
        data.screens["main-menu"]
            .elements
            .iter()
            .any(|element| element.action.as_deref() == Some("menu.quit"))
    );
    let _ = run(&mut data, inverse);

    assert_eq!(data, original);
}

#[test]
fn every_builtin_preview_evaluates_with_unique_names() {
    let data = builtin();
    let mut total = 0usize;
    for (key, screen) in &data.screens {
        let mut seen = std::collections::BTreeSet::new();
        for preview in &screen.previews {
            assert!(
                seen.insert(preview.name.as_str()),
                "screen `{key}` has duplicate preview `{}`",
                preview.name
            );
            let state = GuiState::for_preview(data, key, preview);
            let _ = evaluate(data, &state);
            total += 1;
        }
    }
    assert!(
        total >= 120,
        "expected previews for every reference state, found {total}"
    );
}

#[test]
#[ignore = "perf: run with cargo xtask perf"]
fn perf_evaluates_all_builtin_previews() {
    let data = builtin();
    let states: Vec<GuiState> = data
        .screens
        .iter()
        .flat_map(|(key, screen)| {
            screen
                .previews
                .iter()
                .map(move |preview| GuiState::for_preview(data, key, preview))
        })
        .collect();
    let mut best = f64::MAX;
    let mut total_items = 0usize;
    for _ in 0..5 {
        let start = std::time::Instant::now();
        total_items = states.iter().map(|state| evaluate(data, state).len()).sum();
        best = best.min(start.elapsed().as_secs_f64() * 1000.0);
    }
    eprintln!(
        "evaluate {} previews ({} draw items): {best:.3} ms (best of 5)",
        states.len(),
        total_items
    );
    // 4 µs per draw item: the number of previews grows with the recordings.
    let budget = total_items as f64 * 0.004;
    if !cfg!(debug_assertions) && best > budget {
        if std::env::var_os("EOSTUDIO_PERF_WARN_ONLY").is_some() {
            eprintln!("warning: GUI evaluation perf over budget: {best:.3} ms > {budget:.3} ms");
        } else {
            panic!("GUI evaluation took {best:.3} ms, budget {budget:.3} ms");
        }
    }
}

#[test]
fn preview_state_bar_offsets_list_rows_and_invalid_frames_are_modelled() {
    let data = builtin();
    let preview_state = |screen: &str, state: &str| {
        let preview = data.screens[screen]
            .previews
            .iter()
            .find(|preview| preview.name == state)
            .unwrap_or_else(|| panic!("missing preview {screen}/{state}"));
        GuiState::for_preview(data, screen, preview)
    };
    // A scrollbar can carry an explicit thumb offset instead of deriving it from the scroll row.
    let items = evaluate(data, &preview_state("locker", "scrolled-middle"));
    assert!(items.iter().any(|item| item.element == "scrollbar"
        && matches!(&item.kind, DrawKind::Sprite(sprite) if sprite.y == 98)));
    // List rows expose row and column for per-row visual adjustments (barber highlight pitch 38 vs cell 36).
    let items = evaluate(data, &preview_state("barber", "default"));
    let highlight = items
        .iter()
        .find(|item| item.element == "style-highlight")
        .expect("barber highlight");
    assert!(matches!(&highlight.kind, DrawKind::Sprite(sprite) if sprite.y == 123));
    // A frame outside the sprite sheet draws nothing.
    let mut state = preview_state("menu-loading", "wait");
    state.set("menu.loading.frame", crate::gui::model::GuiValue::Number(4));
    let items = evaluate(data, &state);
    assert!(!items.iter().any(|item| item.element == "spinner"));
}

#[test]
fn only_the_documented_specials_are_allowed() {
    assert_eq!(
        super::model::ALLOWED_SPECIALS,
        &[
            "credits-scroll",
            "hair-styles",
            "map-view",
            "minimap",
            "speech-balloon",
            "damage-number",
            "captcha-picture",
            "document-picture",
        ]
    );
    for name in super::model::ALLOWED_SPECIALS {
        let source = format!(
            r##"key = "demo"
name = "Demo"
kind = "screen"
rect = [0, 0, 640, 480]
layer = 1

[[element]]
id = "special"
name = "Special"
kind = "special"
rect = [0, 0, 10, 10]
special = "{name}"
"##
        );
        assert!(
            parse_screen("gui/screens/demo.toml", &source).is_ok(),
            "{name}"
        );
    }
    let source = r##"key = "demo"
name = "Demo"
kind = "screen"
rect = [0, 0, 640, 480]
layer = 1

[[element]]
id = "special"
name = "Special"
kind = "special"
rect = [0, 0, 10, 10]
special = "graphic-at"
"##;
    let error = parse_screen("gui/screens/demo.toml", source).expect_err("old special is rejected");
    assert!(
        error.message.contains("unknown special"),
        "{}",
        error.message
    );
}

#[test]
fn builtin_gui_data_has_no_unaccepted_findings() {
    for data in [builtin(), builtin_for_preset("0.0.28")] {
        let findings = check(data, None);
        assert!(findings.is_empty(), "{findings:#?}");
    }
}

#[test]
fn builtin_screen_references_are_valid() {
    for (preset, data) in [
        ("0.3.x", builtin()),
        ("0.0.28", builtin_for_preset("0.0.28")),
    ] {
        let screen_findings: Vec<_> = check(data, None)
            .into_iter()
            .filter(|finding| matches!(finding.kind, "missing-screen" | "unknown-screen"))
            .collect();
        assert!(
            screen_findings.is_empty(),
            "{preset} screens reference unknown screens: {screen_findings:#?}"
        );
        let mut effect_entries = Vec::new();
        for (path, text) in super::builtin::builtin_effect_sources_for_preset(preset) {
            if preset == "0.0.28" && !path.starts_with("effects.0028") {
                continue;
            }
            if preset == "0.3.x" && path.starts_with("effects.0028") {
                continue;
            }
            let file = format!("gui/{path}");
            effect_entries.extend(
                parse_effects(&file, text).unwrap_or_else(|error| panic!("{file}: {error}")),
            );
        }
        let effect_findings: Vec<_> = check_effects(data, &effect_entries)
            .into_iter()
            .filter(|finding| matches!(finding.kind, "missing-screen" | "unknown-screen"))
            .collect();
        assert!(
            effect_findings.is_empty(),
            "{preset} effects reference unknown screens: {effect_findings:#?}"
        );
    }
    assert_eq!(builtin().screens["message-board"].closes, ["quest"]);
    assert_eq!(
        builtin_for_preset("0.0.28").screens["message-board"].closes,
        ["quest"]
    );
}

#[test]
fn effect_files_round_trip_canonically_in_both_presets() {
    for preset in ["0.3.x", "0.0.28"] {
        let sources: Vec<_> = super::builtin::builtin_effect_sources_for_preset(preset)
            .into_iter()
            .filter(|(path, _)| *path == "effects.0028.toml" || !path.starts_with("effects.0028"))
            .collect();
        assert!(!sources.is_empty(), "no effects files for {preset}");
        for (path, text) in sources {
            // The 0.0.28 interface has 0.0.28-only actions and effects in the preset overlay.
            if preset == "0.3.x" && path.starts_with("effects.0028") {
                continue;
            }
            let file = format!("gui/{path}");
            let parsed = parse_effects(&file, text).unwrap_or_else(|e| panic!("{file}: {e}"));
            let written = write_effects(&parsed);
            assert_eq!(parse_effects(&file, &written).unwrap(), parsed, "{file}");
            if preset == "0.3.x" || path.starts_with("effects.0028") {
                assert_eq!(written, text, "{file} is not canonical");
            }
        }
    }
    // The 0.0.28 overlay carries the preset-specific effects that the base set
    // cannot express (create-character arrows, inventory buttons, locker, barber).
    let overlay = super::builtin::builtin_sources_for_preset("0.0.28")
        .into_iter()
        .find(|(path, _)| *path == "effects.0028.toml")
        .map(|(_, text)| text)
        .expect("0.0.28 effects overlay");
    let parsed = parse_effects("gui/effects.0028.toml", overlay).expect("0.0.28 effects parse");
    let actions: Vec<&str> = parsed.iter().map(|(action, _)| action.as_str()).collect();
    for expected in [
        "inventory.drop-button",
        "inventory.paperdoll-button",
        "locker.scroll-down",
        "barber.pick-style",
        "menu.pick-hair-style",
    ] {
        assert!(
            actions.contains(&expected),
            "missing {expected} in {actions:?}"
        );
    }
}

#[test]
fn effect_parser_reports_bad_effect_and_writer_round_trips_all_kinds() {
    let bad = r#"
[[effect]]
action = "shop.show-buy"
effect = "teleport"
"#;
    let error = parse_effects("gui/effects.test.toml", bad).expect_err("unknown effect fails");
    assert!(
        error.message.contains("unknown effect"),
        "{}",
        error.message
    );

    let source = r#"
[[effect]]
action = "shop.show-buy"
when = [{ value = "shop.page", is = "menu" }]
effect = "open"
screen = "shop"
page = "buy"

[[effect]]
action = "shop.scroll-down"
effect = "step"
value = "shop.scroll"
by = 2
min = 0
max = 10
wrap = true

[[effect]]
action = "shop.close"
effect = "close"

[[effect]]
action = "shop.back"
effect = "page"
screen = "shop"
page = "menu"

[[effect]]
action = "shop.show-sell"
effect = "set"
value = "shop.scroll"
literal = 0

[[effect]]
action = "shop.toggle"
effect = "toggle"
value = "shop.flag"

[[effect]]
action = "shop.focus"
effect = "focus"
element = "search"

[[effect]]
action = "shop.message"
effect = "message"
message = "shop.row-hover"

[[effect]]
action = "shop.sound"
effect = "sound"
sound = "click"

[[effect]]
action = "shop.select"
effect = "select"
list = "items"
"#;
    let parsed = parse_effects("gui/effects.test.toml", source).expect("effects parse");
    assert_eq!(parsed.len(), 10);
    let written = write_effects(&parsed);
    assert_eq!(
        parse_effects("gui/effects.test.toml", &written).unwrap(),
        parsed
    );
    assert_eq!(
        write_effects(&parse_effects("gui/effects.test.toml", &written).unwrap()),
        written
    );
    assert!(written.contains("when = [{ value = \"shop.page\", is = \"menu\" }]"));
}

#[test]
fn check_effects_reports_unknown_references_and_accepts_runtime_values() {
    use super::checks::{check_effects, effect_value_exists};
    use super::model::EffectKind;
    let data = builtin();
    let effect = |kind| Effect {
        when: Vec::new(),
        kind,
    };
    let findings = check_effects(
        data,
        &[
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Open {
                    screen: "no-such-screen".to_owned(),
                    page: None,
                }),
            ),
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Open {
                    screen: "shop".to_owned(),
                    page: Some("no-such-page".to_owned()),
                }),
            ),
            (
                "shop.scroll-down".to_owned(),
                effect(EffectKind::Set {
                    value: "no.such.value".to_owned(),
                    literal: Some(GuiValue::Number(0)),
                    value_from: None,
                    multiply: 1,
                    add: 0,
                    base: None,
                    base_multiply: 0,
                    max_from: None,
                }),
            ),
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Message {
                    message: "no.such.message".to_owned(),
                }),
            ),
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Sound {
                    sound: "no.such.sound".to_owned(),
                }),
            ),
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Select {
                    list: "no.such.list".to_owned(),
                }),
            ),
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Focus {
                    element: Some("no-such-element".to_owned()),
                }),
            ),
        ],
    );
    let kinds: Vec<&str> = findings.iter().map(|finding| finding.kind).collect();
    for expected in [
        "unknown-screen",
        "unknown-page",
        "unknown-value",
        "unknown-message",
        "unknown-sound",
        "unknown-element",
    ] {
        assert!(kinds.contains(&expected), "missing {expected}: {kinds:?}");
    }
    let valid = check_effects(
        data,
        &[
            (
                "shop.scroll-down".to_owned(),
                effect(EffectKind::Step {
                    value: "shop.scroll".to_owned(),
                    by: 1,
                    min: Some(0),
                    max: None,
                    wrap: false,
                }),
            ),
            (
                "shop.show-buy".to_owned(),
                effect(EffectKind::Page {
                    screen: "shop".to_owned(),
                    page: "buy".to_owned(),
                }),
            ),
            (
                "shop.close".to_owned(),
                effect(EffectKind::Close { screen: None }),
            ),
        ],
    );
    assert!(
        valid.is_empty(),
        "runtime scroll/page values should be accepted: {valid:?}"
    );
    assert!(effect_value_exists(data, "shop.scroll"));
    assert!(effect_value_exists(data, "shop.page"));
    assert!(!effect_value_exists(data, "no.such.value"));
}

#[test]
fn section8_data_corrections_are_present() {
    let k = builtin();
    let old = builtin_for_preset("0.0.28");
    for data in [k, old] {
        for screen in ["login", "account-name-grid", "change-password"] {
            let edit = data.screens[screen]
                .elements
                .iter()
                .find(|element| element.id == "account-name")
                .unwrap_or_else(|| panic!("{screen} account-name"));
            assert_eq!(
                edit.spaces,
                Some(Spaces::Any),
                "{screen} account-name spaces"
            );
        }
        let name = data.screens["create-character"]
            .elements
            .iter()
            .find(|element| element.id == "name")
            .expect("create-character name");
        assert_eq!(name.letter_case, Some(TextCase::Name));
        assert_eq!(name.spaces, Some(Spaces::None));
    }
    let old_password = k.screens["change-password"]
        .elements
        .iter()
        .find(|element| element.id == "old-password")
        .expect("change-password old-password");
    assert!(!old_password.password);
    let kind3 = k.screens["input-box"]
        .elements
        .iter()
        .find(|element| element.id == "edit")
        .expect("input-box edit")
        .cases
        .iter()
        .find(|case| {
            case.when.iter().any(|condition| {
                format!("{condition:?}").contains("game.input_box_kind")
                    && format!("{condition:?}").contains("3")
            })
        })
        .expect("kind 3 case");
    assert_eq!(kind3.fields.letter_case, Some(TextCase::Name));
    assert_eq!(
        k.messages.messages["spells.not-held"].trigger,
        MessageTrigger::Key
    );
    let name_label = k.screens["actor-overlays"]
        .elements
        .iter()
        .find(|element| element.id == "name-label-text")
        .expect("name label text");
    assert_eq!(name_label.rect, [1, 0, 400, 20]);
    assert_eq!(k.sprites["form.scrollbar"].rect, [330, 0, 55, 240]);
    for (index, name) in [
        "Loading Spinner Frame 1",
        "Loading Spinner Frame 2",
        "Loading Spinner Frame 3",
        "Loading Spinner Frame 4",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            k.sprites[&format!("menu.loading-frame-{index}")].name,
            *name
        );
    }
    let barber = k.screens["barber"]
        .elements
        .iter()
        .find(|element| element.id == "background")
        .expect("barber background");
    assert_eq!(barber.hit, Some([0, 0, 425, 270]));
}

#[test]
fn every_screen_in_both_presets_has_one_main_preview() {
    for preset in ["0.3.x", "0.0.28"] {
        let data = super::builtin_for_preset(preset);
        for (key, screen) in &data.screens {
            let mains: Vec<&str> = screen
                .previews
                .iter()
                .filter(|preview| preview.main)
                .map(|preview| preview.name.as_str())
                .collect();
            assert_eq!(
                mains.len(),
                1,
                "{preset} screen {key} should have exactly one main preview, found {mains:?}"
            );
        }
    }
}
