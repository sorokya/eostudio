use super::parse::*;
use super::write::*;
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
