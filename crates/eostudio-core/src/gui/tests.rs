use super::parse::*;
use super::write::*;
use std::collections::BTreeMap;

use super::*;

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
"##;
    let theme = parse_theme("gui/theme.toml", source).expect("theme parses");
    let text = write_theme(&theme);
    assert_eq!(parse_theme("gui/theme.toml", &text).unwrap(), theme);
    assert_eq!(write_theme(&parse_theme("gui/theme.toml", &text).unwrap()), text);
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
hover = "ok"
open = ["background"]
[preview.values]
"demo.page" = "b"
"##;
    let screen = parse_screen("gui/screens/demo.toml", source).expect("screen parses");
    let text = write_screen(&screen);
    assert_eq!(parse_screen("gui/screens/demo.toml", &text).unwrap(), screen);
    assert_eq!(write_screen(&parse_screen("gui/screens/demo.toml", &text).unwrap()), text);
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
    assert!(items.iter().any(|item| matches!(&item.kind, DrawKind::Text(text) if text.text == "0.3.29V -h: 127.0.0.1")));
    // Inclusive click bounds of the Create Account button: [30, 280, 181, 41].
    for (x, y) in [(30, 280), (210, 319), (30, 319), (210, 280)] {
        let hit = hit_test(data, &state, x, y).expect("inside");
        assert_eq!(hit.action.as_deref(), Some("menu.create-account"), "{x},{y}");
    }
    // The click areas of neighbouring main-menu buttons overlap on the boundary row;
    // the later drawn Play button is the topmost hit there (Sys_mouse.cpp:4531-4532).
    assert_eq!(
        hit_test(data, &state, 210, 320).unwrap().action.as_deref(),
        Some("menu.play")
    );
    for (x, y) in [(29, 280), (211, 280), (30, 279), (30, 321)] {
        let hit = hit_test(data, &state, x, y);
        assert_ne!(hit.and_then(|hit| hit.action).as_deref(), Some("menu.create-account"), "{x},{y}");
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
    let parts = super::template::parse_template("Hello {name|upper} {text:game.Hello} {{x}} {missing}").unwrap();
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
fn list_rows_expand_and_hit_test_returns_entry() {
    let data = builtin();
    let mut state = GuiState::new(data);
    state.open("shop");
    state.values.insert("shop.page".to_owned(), GuiValue::Text("buy".to_owned()));
    let rows = vec![
        GuiValue::Map([
            ("item.name".to_owned(), GuiValue::Text("apple".to_owned())),
            ("item.price".to_owned(), GuiValue::Number(5)),
            ("item.type".to_owned(), GuiValue::Number(1)),
        ].into_iter().collect()),
        GuiValue::Map([
            ("item.name".to_owned(), GuiValue::Text("sword".to_owned())),
            ("item.price".to_owned(), GuiValue::Number(120)),
            ("item.type".to_owned(), GuiValue::Number(1)),
        ].into_iter().collect()),
    ];
    state.values.insert("shop.items".to_owned(), GuiValue::List(rows));
    let items = evaluate(data, &state);
    let names: Vec<String> = items
        .iter()
        .filter_map(|item| match &item.kind {
            DrawKind::Text(text) if item.element == "item-name" => Some(text.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(names, vec!["Apple", "Sword"]);
    assert!(items.iter().any(|item| item.element == "item-name" && item.list_entry == Some(1)));
    // Shop window is at (49, 13); list items start at (18, 50), row height 37.
    let hit = hit_test(data, &state, 49 + 18 + 80, 13 + 50 + 37 + 10).expect("row hit");
    assert_eq!(hit.element, "items");
    assert_eq!(hit.list_entry, Some(1));
    assert_eq!(hit.action.as_deref(), Some("shop.pick"));
    assert_eq!(hit.status_message.as_deref(), Some("Sword: 120"));
}

#[test]
fn conditions_compare_values_and_test_elements() {
    let data = builtin();
    let mut state = GuiState::new(data);
    state.open("amount-box");
    // Kind 2 shows the junk title and prompt.
    state.values.insert("game.amount_box_kind".to_owned(), GuiValue::Number(2));
    state.texts.insert("game.58".to_owned(), "Junk it?".to_owned());
    let items = evaluate(data, &state);
    assert!(items.iter().any(|item| item.element == "title"));
    assert!(items.iter().any(|item| matches!(&item.kind, DrawKind::Text(t) if item.element == "prompt" && t.text == "Junk it?")));
    // Unknown kind hides title and prompt (fails the any/when guard).
    state.values.insert("game.amount_box_kind".to_owned(), GuiValue::Number(99));
    let items = evaluate(data, &state);
    assert!(!items.iter().any(|item| item.element == "title"));
    assert!(!items.iter().any(|item| item.element == "prompt"));
}

#[test]
fn preview_state_sets_hover_and_open_screens() {
    let data = builtin();
    let screen = data.screens.get("main-menu").unwrap();
    let preview = Preview {
        name: "hover".to_owned(),
        hover: Some("credits".to_owned()),
        pressed: None,
        focused: None,
        open: Vec::new(),
        values: [("menu.background".to_owned(), GuiValue::Text("menu.background-134".to_owned()))]
            .into_iter()
            .collect(),
    };
    let state = GuiState::for_preview(data, "main-menu", &preview);
    assert_eq!(state.open_screens, vec!["main-menu"]);
    let _ = screen;
    let items = evaluate(data, &state);
    let credits = items.iter().find(|item| item.element == "credits").unwrap();
    assert!(matches!(&credits.kind, DrawKind::Sprite(sprite) if sprite.state.as_deref() == Some("hover")));
    let background = items.iter().find(|item| item.element == "background").unwrap();
    assert!(matches!(&background.kind, DrawKind::Sprite(sprite) if sprite.sprite_key == "menu.background-134"));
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
        },
    );
    data.texts.insert(
        "game.Hi".to_owned(),
        TextDef { key: "game.Hi".to_owned(), table: 1, line: 1 },
    );
    data.values.insert(
        "demo.list".to_owned(),
        ValueDef {
            key: "demo.list".to_owned(),
            name: "List".to_owned(),
            kind: ValueType::List,
            description: String::new(),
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
    let kinds: std::collections::BTreeSet<&str> = findings.iter().map(|finding| finding.kind).collect();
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
        assert!(kinds.contains(kind), "missing finding kind {kind}: {findings:?}");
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
        },
    );
    let sizes = |_file: u32, _graphic: u32| Some((16, 16));
    let findings = check(&sprites, Some(&sizes));
    assert!(findings.iter().any(|finding| finding.kind == "cut-out-outside-bitmap"));
}

#[test]
fn edits_return_inverses_for_undo() {
    let builtin = builtin();
    let original = builtin.clone();
    let mut data = builtin.clone();

    let run = |data: &mut GuiData, edit: GuiEdit| -> GuiEdit {
        let inverse = apply_edit(data, builtin, edit).expect("edit applies");
        inverse
    };

    let _inverse = run(
        &mut data,
        GuiEdit::ChangeField {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
            value: ElementField::Text(Some("Hello {menu.version_line}".to_owned())),
        },
    );
    assert_eq!(
        data.screens["main-menu"].elements.iter().find(|e| e.id == "version").unwrap().text.as_deref(),
        Some("Hello {menu.version_line}")
    );
    let _inverse = run(&mut data, _inverse);
    let _ = _inverse;

    let _inverse = run(
        &mut data,
        GuiEdit::MoveElement {
            screen: "main-menu".to_owned(),
            element: "play".to_owned(),
            dx: 5,
            dy: -3,
        },
    );
    assert_eq!(
        data.screens["main-menu"].elements.iter().find(|e| e.id == "play").unwrap().rect,
        [30, 317, 179, 39]
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::ResizeElement {
            screen: "main-menu".to_owned(),
            element: "play".to_owned(),
            rect: [30, 317, 200, 40],
        },
    );
    let _inverse = run(&mut data, _inverse);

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
    let _inverse = run(
        &mut data,
        GuiEdit::AddElement {
            screen: "main-menu".to_owned(),
            index: 1,
            element: new_element,
        },
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::DuplicateElement {
            screen: "main-menu".to_owned(),
            element: "play".to_owned(),
            new_id: "play-copy".to_owned(),
        },
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::ReorderElement {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
            to_index: 0,
        },
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::ReparentElement {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
            parent: Some("background".to_owned()),
        },
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::ResetElement {
            screen: "main-menu".to_owned(),
            element: "version".to_owned(),
        },
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::ResetFile {
            file: GuiFileKind::Theme,
        },
    );
    let _inverse = run(&mut data, _inverse);

    let _inverse = run(
        &mut data,
        GuiEdit::RenameKey {
            kind: RenameKind::Value,
            old: "menu.background".to_owned(),
            new: "menu.backdrop".to_owned(),
        },
    );
    assert!(data.values.contains_key("menu.backdrop"));
    assert!(!data.values.contains_key("menu.background"));
    assert!(data.screens["main-menu"]
        .elements
        .iter()
        .any(|element| element.value.as_deref() == Some("menu.backdrop")));
    let _inverse = run(&mut data, _inverse);
    let _ = _inverse;

    let _inverse = run(
        &mut data,
        GuiEdit::RenameKey {
            kind: RenameKind::Action,
            old: "menu.exit".to_owned(),
            new: "menu.quit".to_owned(),
        },
    );
    assert!(data.screens["main-menu"]
        .elements
        .iter()
        .any(|element| element.action.as_deref() == Some("menu.quit")));
    let _inverse = run(&mut data, _inverse);
    let _ = _inverse;

    assert_eq!(data, original);
    let _ = _inverse;
}
