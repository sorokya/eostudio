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
