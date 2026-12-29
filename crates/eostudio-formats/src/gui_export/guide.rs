//! GUIDE.md generator: plain-language instructions for reading the export,
//! with all value, action, message, sound and text tables generated from the
//! resolved data.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::model::{ExportElement, ExportValue, GuiExport};

pub const LICENSE_NOTE: &str = "The pictures in sprites/ and pictures/ are cut or composed from the user's own Endless Online game files. \
The exported pictures carry whatever rights the original game artwork has. The data tables describe the interface \
layout and behavior and are provided so another client can draw and use it.";

fn effect_summary(effect: &super::model::ExportEffect) -> String {
    use super::model::ExportEffectKind as K;
    match &effect.kind {
        K::Open { screen, page } => match page {
            Some(page) => format!("open {screen} ({page})"),
            None => format!("open {screen}"),
        },
        K::Close { screen } => match screen {
            Some(screen) => format!("close {screen}"),
            None => "close this screen".to_owned(),
        },
        K::Page { screen, page } => format!("page {screen}={page}"),
        K::Set {
            value,
            literal,
            value_from,
            multiply,
            add,
            base,
            base_multiply,
            max_from,
        } => {
            let source = match (literal, value_from) {
                (Some(literal), _) => value_text(literal),
                (None, Some(from)) => format!("from {from}"),
                (None, None) => "nothing".to_owned(),
            };
            let mut text = format!("set {value}={source}");
            if *multiply != 1
                || *add != 0
                || base.is_some()
                || *base_multiply != 0
                || max_from.is_some()
            {
                let _ = write!(
                    text,
                    " (multiply={multiply}, add={add}, base={}, base_multiply={base_multiply}, max_from={})",
                    base.as_deref().unwrap_or("-"),
                    max_from.as_deref().unwrap_or("-")
                );
            }
            text
        }
        K::Toggle { value } => format!("toggle {value}"),
        K::Step {
            value,
            by,
            min,
            max,
            wrap,
        } => format!(
            "step {value} by {by} [{}..{}, wrap={wrap}]",
            min.map_or_else(|| "-".to_owned(), |value| value.to_string()),
            max.map_or_else(|| "-".to_owned(), |value| value.to_string())
        ),
        K::Focus { element } => match element {
            Some(element) => format!("focus {element}"),
            None => "clear focus".to_owned(),
        },
        K::Message { message } => format!("message {message}"),
        K::Sound { sound } => format!("sound {sound}"),
        K::Select { list } => format!("select {list}"),
        K::Keypad {
            operation,
            value,
            column,
            row,
            max_length,
        } => format!(
            "keypad {operation} {value} column={} row={} max={}",
            column.as_deref().unwrap_or("-"),
            row.as_deref().unwrap_or("-"),
            max_length.map_or_else(|| "-".to_owned(), |value| value.to_string())
        ),
        K::Type { element, text } => format!("type {element} {text:?}"),
    }
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn table(out: &mut String, headers: &[&str], rows: &[Vec<String>]) {
    let _ = write!(out, "|");
    for header in headers {
        let _ = write!(out, " {} |", escape_cell(header));
    }
    let _ = writeln!(out);
    let _ = write!(out, "|");
    for _ in headers {
        out.push_str("---|");
    }
    let _ = writeln!(out);
    for row in rows {
        let _ = write!(out, "|");
        for cell in row {
            let _ = write!(out, " {} |", escape_cell(cell));
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out);
}

fn strip_source_parentheses(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '(' {
            let mut depth = 1;
            let mut end = index + 1;
            while end < chars.len() && depth > 0 {
                if chars[end] == '(' {
                    depth += 1;
                } else if chars[end] == ')' {
                    depth -= 1;
                }
                end += 1;
            }
            let inner: String = chars[index + 1..end.saturating_sub(1)].iter().collect();
            let source = [
                ".cpp",
                ".h",
                "::",
                "Ctrl_",
                "Sys_",
                "Gfx_",
                "TMainForm",
                "docs/",
                "Packetproces",
                "Config::",
            ]
            .iter()
            .any(|needle| inner.contains(needle));
            if !source {
                out.push(chars[index]);
                out.push_str(&inner);
                if end <= chars.len() {
                    out.push(')');
                }
            }
            index = end;
        } else {
            out.push(chars[index]);
            index += 1;
        }
    }
    out
}

fn plain_description(text: &str) -> String {
    let mut text = strip_source_parentheses(text)
        .replace("built-in", "default")
        .replace("from Ctrl_credits.cpp: ", "from the default credit list: ")
        .replace("NetClient::Capitalize", "the client")
        .replace("DialogText_LockerFullHold", "the locker-full message")
        .replace(" as built in Ctrl_learn.cpp:447-459", "")
        .replace(" as built in Ctrl_inventory.cpp:345-357", "")
        .replace("shared Ctrl_tooltip.cpp tip", "shared tooltip")
        .replace("Each controller sets", "Each screen sets")
        .replace("the same class as", "the same style as")
        .replace("CaptchaController::reward", "captcha reward")
        .replace("ClassValue::name", "class name")
        .replace(
            "ItemValues::GetName(ItemId_Gold), uncapitalized.",
            "the gold item name, uncapitalized.",
        )
        .replace("ItemValue::required_level", "item required level")
        .replace("ItemValue::name", "item name")
        .replace("ItemValue::weight", "item weight")
        .replace("ItemValues::GetKeyName", "key item name")
        .replace("NpcValue::name", "NPC name")
        .replace("SkillValue::name", "skill or spell name")
        .replace("MapController::GetWarpLevel", "warp level")
        .replace("PopupElement::Show", "popup placement")
        .replace("VerityShowWeaknessPopup", "the weakness popup")
        .replace("players->GetName", "the player's name")
        .replace("Show(260, 130)", "placement (260, 130)")
        .replace(
            "Tooltip::ShowItemCount or Tooltip::ShowSpell",
            "the tooltip builder",
        )
        .replace("Tooltip::ShowItemCount", "the item-count tooltip builder")
        .replace("Tooltip::ShowSpell", "the spell tooltip builder")
        .replace("Tooltip::Measure", "the tooltip measure rule");
    if let Some(colon) = text.find(": ")
        && text[..colon].contains("::")
    {
        text = text[colon + 2..].trim_start().to_owned();
    }
    while text.contains(" .") {
        text = text.replace(" .", ".");
    }
    while text.contains(" ,") {
        text = text.replace(" ,", ",");
    }
    while text.contains(", ;") {
        text = text.replace(", ;", ";");
    }
    while text.contains("  ") {
        text = text.replace("  ", " ");
    }
    text
}

fn value_text(value: &ExportValue) -> String {
    match value {
        ExportValue::Flag(flag) => flag.to_string(),
        ExportValue::Number(number) => number.to_string(),
        ExportValue::Text(text) => text.clone(),
        ExportValue::List(items) => {
            let inner: Vec<String> = items.iter().map(value_text).collect();
            format!("[{}]", inner.join(", "))
        }
        ExportValue::Map(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(key, value)| format!("{key} = {}", value_text(value)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    }
}

fn opt_pair(value: Option<[i32; 2]>) -> String {
    value.map_or_else(String::new, |[a, b]| format!("[{a}, {b}]"))
}

fn opt_rect(value: Option<[i32; 4]>) -> String {
    value.map_or_else(String::new, |[a, b, c, d]| format!("[{a}, {b}, {c}, {d}]"))
}

/// Generates the full GUIDE.md text for one resolved export.
pub fn guide(model: &GuiExport) -> String {
    let mut out = String::new();
    out.push_str(
        r###"# Endless Online interface export guide

This folder is a complete, resolved description of the Endless Online interface. A C# client
(BepInEx, MonoGame, WPF, WinForms or any other UI stack) can read `gui.json` or the XML files
under `gui/` and draw the screens, handle clicks and edits, show status messages and play
sounds without reading any other source code. Every style, color, sprite cut, value default,
message, action, effect and string is in the export.

## Quick start for a C# client

1. **Read the model.** `gui.json` is UTF-8 JSON; `gui/shared.xml` plus one `gui/<screen>.xml`
   per screen is the same model as XML. `gui.schema.json` and `gui.xsd` describe the fields.
   Use `System.Text.Json` (or `System.Xml.Linq`); all field names are the exact snake_case
   names written here. Numbers are whole numbers, rectangles are `[x, y, width, height]` and
   colors are `#rrggbb`.
2. **Load the pictures.** For every sprite in `sprites`, load each `cuts[state].image` (a path
   relative to this folder), and remember whether the cut is black-keyed. Load sample pictures
   from `pictures` the same way. If an `image` is null, the source game graphic was not
   available when this folder was written; load `file` and `resource` from the player's own
   `gfxNNN.egf` game libraries or draw a placeholder.
3. **Build the screen state.** Start with every value in `values`: use its `sample` when
   present, otherwise the type default (empty text, 0, false, first graphic choice or 0, empty
   map for a figure, empty list for a list). Apply runtime/server values on top. A screen's
   `<key>.page` defaults to the first of its `pages`, and `<key>.scroll` defaults to 0.
4. **Open screens.** Open the screens the application needs plus their `behind` surroundings;
   a screen's `sample` gives the main preview's values and `open` list for a quick first look.
   Sort open screens by `layer` ascending (ties keep their open order).
5. **Draw in order.** For each open screen whose `when` holds, draw its elements in array
   order. Resolve conditions and the first matching case, place elements with their parent,
   list cell, `follow`, `shift`, `width`/`height` and `clip`, and draw the element kind. Items
   with `in_front` draw after all normal items of all screens.
6. **Handle input locally and talk to the server.** Hit-test click and hover areas, update
   focus/hover/pressed/scroll values, run the action's data `effects`, show `messages`, and
   emit an event for actions that the game or server must answer. Draw the screens and text
   the server's reply requires. The "Server responsibilities" section lists what comes from
   the server rather than from this data.

A minimal C# start looks like this:

```csharp
using System.Text.Json;

using var stream = File.OpenRead("gui.json");
using var export = JsonDocument.Parse(stream);
var root = export.RootElement;
// Read screens, values, theme, sprites and pictures into your own classes,
// then follow the drawing and input rules below.
```

## Files in this folder

- `gui.json` — the complete resolved model as one JSON file (when the JSON format was chosen).
- `gui/shared.xml` and `gui/<screen>.xml` — the same model as XML: one shared file for theme,
  sprites, values, actions, messages, texts and sounds, and one file per screen.
- `sprites/*.png` — sprite pictures cut from the interface graphics with real transparency.
  In the one-file-per-part mode each state is its own PNG and a sprite with frames is a strip;
  in the one-sheet-per-graphic mode there is one PNG per source graphic and the data holds the
  crop rectangles.
- `pictures/*.png` — item, spell, NPC and figure pictures used by the sample values and
  previews, so the example page works on its own. `pictures` in the model lists each one with
  its picture kind, graphics library and frame rectangle. If the export was made with the
  "Include item, spell and NPC pictures" option, this folder also holds every item, spell and
  NPC picture from the project records, named `<kind>-<number>.png`. You can resolve any other
  picture number with `theme.picture_kind` as described below.
- `gui.schema.json` — JSON Schema (draft 2020-12) for `gui.json`.
- `gui.xsd` — XML Schema for `gui/shared.xml` and `gui/<screen>.xml`.
- `GUIDE.md` — this guide.
- `read_export.py` — a small standard-library Python example that prints parts and click areas.
- `example/index.html`, `example/viewer.js`, `example/gui.js` — a dependency-free browser
  viewer that reads only the export and opens straight from disk.

### XML encoding

XML uses the same field names as JSON. A value element carries `t`: `s` for text, `n` for a
whole number, `b` for true/false, `z` for null, `o` for an object and `a` for a list. Object
children are named after their fields; map keys that are not valid XML names use
`<entry name="...">`. `gui/shared.xml` has the root `<gui-shared>`; each screen file has the
root `<screen>` and repeats the screen's `key`. Arrays contain `<item>` children.

### License

"###,
    );
    out.push_str(LICENSE_NOTE);
    out.push_str("\n\n");
    let _ = writeln!(
        out,
        "This export has {} screen(s), {} sprite(s), {} value(s), {} action(s), {} message(s), \
{} text(s) and {} sound(s). The screen is {}x{} pixels.\n",
        model.screens.len(),
        model.sprites.len(),
        model.values.len(),
        model.actions.len(),
        model.messages.messages.len(),
        model.texts.len(),
        model.sounds.len(),
        model.screen.width,
        model.screen.height
    );

    out.push_str(
        r###"## Coordinates and rectangles

The screen is `screen.width` by `screen.height` pixels (640x480 for the original client). X grows
to the right, Y grows down, and every coordinate is a whole number. A rectangle is
`[x, y, width, height]` with `x, y` at its top-left corner. Rectangles on an element are relative
to the parent element's top-left corner, or to the screen origin when the element has no parent.
All divisions in this guide are whole-number divisions truncating toward zero unless `f64` is
named; for example `whole(50 * 3 / 15) = 10`.

`hit` is the click area when it differs from `rect`; `hover_hit` is the hover area when that
differs from the click area; `hit_shape` is a polygon given as `[[x, y], ...]`, and a point on an
edge counts inside. The picture and the click area are deliberately separate: the interface
often paints a larger or smaller area than it tests. `in_front` moves an element to the front
draw pass, and `clip` cuts off an element and its children to a rectangle in parent coordinates.

## Drawing order and visibility

1. A screen draws only while it is open and its `when` conditions hold. Test its `layouts` in
   order; the first matching layout replaces the screen `rect` and `draggable` rectangle.
2. Open screens are sorted by `layer` ascending: lower layers draw first, higher layers cover
   them. Ties keep the order in which the screens were opened.
3. Inside a screen, `elements` are processed in array order. A child element (whose `parent`
   names another element) is drawn at that place relative to its parent. Children of a `list`
   are not drawn once for the list element: they are drawn once for each visible entry, relative
   to that entry's cell.
4. An element draws only when its `when` conditions hold and `hidden` is false. The first
   matching `case` replaces the fields it lists. Then resolve `sprite_value`, `color_value`,
   `style_value`, `alpha_value` and `width`/`height` looks, place the element (`follow`, then
   `shift`), clip it, and draw its kind. A hidden parent hides its children.
5. Normal items go into the current screen's draw list in element order. Any element with
   `in_front: true` (and its children) is drawn after every normal item of every open screen,
   in the same relative order; click/hover testing checks front items first because they are on
   top. This is how inventory buttons draw over an item tooltip.
6. `alpha` is the blend level: 0 is invisible and 255 is solid. `transparent: "black"` skips
   pure black `(0, 0, 0)` source pixels; `"none"` draws every pixel. For other alpha values blend
   per RGB channel as `destination + ((source - destination) * alpha >> 8)`; when `alpha == 128`
   use the exact half blend `((dst & 0xFE) >> 1) + ((src & 0xFE) >> 1)` per channel; `alpha == 255`
   copies the source. Fills blend the same way; text multiplies its glyph coverage by alpha.

## Conditions, cases and conditional visibility

A condition list such as `when` holds when **all** entries hold. A condition is one of:

- `{ "all": [ ... ] }` — every condition holds.
- `{ "any": [ ... ] }` — at least one condition holds.
- `{ "value": "shop.page", "is": "buy" }` — value test with `is`, `not`, `more_than`, `less_than`
  or `empty`. Literals are text, whole numbers or true/false; an operand `{ "value": "other" }`
  compares two values.
- `{ "hovered": "buy-row" }`, `{ "pressed": "ok" }`, `{ "focused": "name" }` — pointer hover,
  pressed element or focused edit test. List entries are `list#index` (first is `list#0`);
  scrollbar parts are `bar#up`, `bar#down`, `bar#thumb`; slider knobs are `slider#knob`.

Comparison rules are exact: `is`/`not` compare numbers with numbers, flags with flags, and text
with text; a number and text compare when the text parses as a whole number after trimming. A
missing value equals empty text, so `is: ""` is true for a missing value; flags never equal a
number or text. `more_than`/`less_than` parse either side as a whole number (flag 0 or 1) and are
false when either side is not a number. `empty: true` matches a missing value, empty text, empty
list or empty map, and is false for numbers and flags. A bare `{"hovered": "x"}` means true;
`is: false` or `not: true` tests false. `hovered` also matches list entries or parts under the
named element (`bar#0` matches `bar`); `pressed` and `focused` need the exact id. An empty `when`
list is true.

An element may carry `cases` (`[[element.case]]`). Each case has a `when` list and only the fields
it changes. The first case that holds replaces those fields in order; a field written `null`
clears an optional field. A case `hidden: true` hides the element and its children. `layouts` use
the same condition syntax.

## Values, templates, looks and strings

`values` maps each value key to its `name`, `type`, `description` (one plain sentence for a
game designer), optional `details` with the exact rule, formula, limits and source for a client
writer (not shown on screen), optional `sample`, `fields` and `choices`. Types are `text`, `number`, `flag`, `choice`, `color`, `graphic`, `figure` and
`list`. A color value is a theme color name or `#rrggbb`. A list value holds objects; inside a
list element each entry also has `item.index`, `item.hovered`, `item.selected`, `item.row` and
`item.column`. Every screen has `<screen>.page` (default first page) and `<screen>.scroll`
(default 0). Defaults when a sample is absent are empty text, 0, false, first graphic choice or
0, an empty map for a figure and an empty list for a list.

Text fields are templates:

- `{value}` inserts a value; missing values become empty text; numbers and flags use their usual
  text (`true`/`false`); lists and maps become empty text.
- `{text:Name}` inserts the words of the `texts` entry named `Name` (already included in the
  export's `texts` table); an unknown name becomes empty text.
- `{value|capitalize}` folds the first character to upper case and keeps the rest;
  `{value|lower}` and `{value|upper}` change the whole text. `{{` is one literal brace; a single
  `}` is also a literal brace.
- A malformed template (unclosed `{`, empty placeholder or unknown filter) is drawn as its own
  literal text. Whitespace around the value name is trimmed.

Value lookup inside a list entry tries the full `item.*` key first and then the key without the
`item.` prefix; `item.hovered` and `item.selected` default to false. A dotted key also searches
maps stored under its prefixes (so `menu.character_1.occupied` finds the field inside the
`menu.character_1` map). If still missing, use the value definition's `sample`, then the type
default. A numeric lookup accepts a number, a flag (0/1), or trimmed text that parses as a whole
number; anything else is missing. A text lookup turns numbers/flags into text and gives empty
text for lists, maps and missing values.

Some fields accept a look from a value instead of a fixed value: `color`, `style`, `sprite`,
`state`, `alpha`, `width`, `height`, `frame`, `min`, `max`, `direction`, `cell_height` and
`position` may be a literal or `{ "value": "item.color" }`. A missing number reference leaves the
field at its default (0 for min, 100 for max and bar max, rect width for bar length, 16 for the
list cell-height fallback). Colors are `#rrggbb` or a `theme.colors` name; an unknown or malformed
color draws black `#000000`.

### Strings and string tables

`texts` is the full string table needed by this interface. Each entry gives its `key`, the
client `table` number (the datNNN string table), the `line` in that table and the actual `text`
words when the table was available. `messages` entries carry `text` (the template, possibly with
`{text:...}` and value placeholders) and `text_resolved` (with `{text:...}` already replaced by
the words; value placeholders still need the client to fill them from current values). Category
labels also have `label` and `label_resolved`. If a `text`/`text_resolved` or `text` in `texts`
is null or empty, fall back to the key or an empty string. C# clients can keep the exported words
directly and need not parse the game's EDF string files.

### Table of values in this export

### Values

"###,
    );

    let mut rows = Vec::new();
    for value in model.values.values() {
        let sample = value.sample.as_ref().map(value_text).unwrap_or_default();
        let mut detail = plain_description(&value.description);
        if !value.fields.is_empty() {
            let fields: Vec<String> = value
                .fields
                .iter()
                .map(|field| format!("{}: {}", field.key, field.name))
                .collect();
            let _ = write!(detail, " Fields: {}.", fields.join(", "));
        }
        if !value.choices.is_empty() {
            let _ = write!(detail, " Choices: {}.", value.choices.join(", "));
        }
        rows.push(vec![
            value.key.clone(),
            value.name.clone(),
            format!("{:?}", value.kind).to_ascii_lowercase(),
            detail,
            sample,
        ]);
    }
    table(
        &mut out,
        &["value", "name", "type", "description", "sample"],
        &rows,
    );

    out.push_str(
        r###"## Theme, text drawing, fonts and colors

`theme.colors` defines every named color as `#rrggbb`. `theme.styles` defines named text styles:
`face`, point `size`, `color` (theme name or `#rrggbb`), `underline`, `bold`, and the resolved
`color_hex`. A label or edit may override `color`, `size`, `underline` and `bold`; when neither a
style nor an override supplies a field, use `theme.default_style` (MS Sans Serif, 8 point, black
`#000000`, not underlined, not bold). A style's color name resolves through `theme.colors`.
`size` is a Windows point size.

The interface uses two font faces: `MS Sans Serif` and `Arial`. They are not copied into this
folder; use the same Windows faces in C# (GDI `System.Drawing`, WPF/DirectWrite, or a
metric-compatible substitute). The original client's MS Sans Serif strikes are 8, 10 and 12 point
(cell height/ascent in pixels at 96 DPI: 8 pt 13/11, 10 pt 16/13, 12 pt 20/16); if a style asks
for 7 pt, use the system 7 pt face or the closest strike. Arial uses metric-compatible sizes:
6 pt 9/8, 7 pt 11/9, 8 pt 13/10, 9 pt 14/11, 10 pt 15/12, 16 pt 24/20, 20 pt 31/25. Align the
top of the text line at the item's `y`, draw the baseline at `y + ascent`, and adjust Arial's
cell ascent to the Windows values above (the ink top stays at `y`). Underline at
`y + ascent + 1` with the measured line width. Arial bold uses its real bold face; MS Sans Serif
has no separate bold strike, so GDI synthetic bold adds one pixel per character advance and one
extra pixel at the end of the string.

Measure text with the actual font's advances and kerning, not a fixed width table. Label
`align` is `left`, `center` or `right`; x is then the left point, middle or right point, and
alignment uses the measured line width. Labels split on newlines; `line_height` (default 16)
sets the y step between lines, `max_lines` truncates, and `wrap > 0` wraps at that pixel width:
add characters until the width reaches `wrap`, break after the last space in that range (keeping
the trailing space) and skip leading spaces on the next line; a paragraph that fits stays one
line, and an empty paragraph is one empty line. `wrap = 0` only splits on newlines. An empty
label draws nothing. Within a list, a label text starting with `*` when `item.link` is true
drops that marker.

A sprite with `transparent: "black"` uses pure black as the color key and skips those source
pixels; `transparent: "none"` draws every pixel. Alpha blending and the exact half-blend at 128 are described under "Drawing order
and visibility". Text coverage multiplies the text `alpha` (`coverage * alpha / 255`).

### Edit looks

An edit element's `look` names a rule in `theme.edit_look` (default `standard`). `body` is the
sprite key for the box body cut to `min(width, body_sprite_width + 3) - 3` at `(x, y)`, `end` is
the sprite key for the right end piece at `(x + width - 3, y)`, and `text_offset` (default
`[5, 3]`) places the text inside the box. `rounded` draws a code-drawn GDI RoundRect instead of
the body/end sprites, using `radius = [radius_x, radius_y]`, `fill`, `line` and optional
`inner_line` (two 1-pixel inner lines along the top and left); rows are inset by the RoundRect
corner rule, with the line pen on the first and last rows and both sides. `strength` draws the
password strength meter with the named sprites and pixel offsets: `place` from the right edge
and top, `back_place`/`fill_place` from the right edge and bottom, `alpha` (default 25),
`fill_step` per score point and a 1-pixel-high fill at row `whole(level / 2)` clamped to 0..5;
`words` gives the four labels by score bands `0..=4`, `5..=6`, `7..=9`, `10`, placed by
`words_place`, and `colors` gives their theme colors.

Password strength score: start `max(0, length - 6)`; add 1 for an upper-case character, 1 for
any character at or after `a` (the client's test has no upper bound), 1 for at least one digit,
and 1 for at least one symbol in `! _ + - * ^ @ &`. `kinds` counts digit, upper, lower and
symbol kinds. If `kinds <= 1` and score > 5 cap at 5; if `kinds <= 2` cap at 6 (7 when length >=
16); if `kinds >= 4` add 1; finally cap at 10.

### Theme tables

"###,
    );

    let mut rows = Vec::new();
    for (name, value) in &model.theme.colors {
        rows.push(vec![name.clone(), value.clone()]);
    }
    table(&mut out, &["color", "value"], &rows);
    let mut rows = Vec::new();
    for (name, style) in &model.theme.styles {
        rows.push(vec![
            name.clone(),
            style.face.clone(),
            style.size.to_string(),
            style.color.clone(),
            style.color_hex.clone().unwrap_or_default(),
            style.underline.to_string(),
            style.bold.to_string(),
        ]);
    }
    table(
        &mut out,
        &[
            "style",
            "face",
            "size",
            "color",
            "color hex",
            "underline",
            "bold",
        ],
        &rows,
    );
    let mut rows = Vec::new();
    for (name, look) in &model.theme.edit_look {
        rows.push(vec![
            name.clone(),
            look.body.clone().unwrap_or_default(),
            look.end.clone().unwrap_or_default(),
            format!("[{}, {}]", look.text_offset[0], look.text_offset[1]),
            look.rounded
                .as_ref()
                .map(|rounded| {
                    format!(
                        "radius [{}, {}] fill {} line {} inner {}",
                        rounded.radius[0],
                        rounded.radius[1],
                        rounded.fill,
                        rounded.line,
                        rounded.inner_line.as_deref().unwrap_or("-")
                    )
                })
                .unwrap_or_default(),
            look.strength
                .as_ref()
                .map(|strength| {
                    format!(
                        "{} / {} / {} place [{}, {}] back [{}, {}] fill [{}, {}] alpha {} step {} words [{}, {}] colors {}",
                        strength.sprite,
                        strength.back,
                        strength.fill,
                        strength.place[0],
                        strength.place[1],
                        strength.back_place[0],
                        strength.back_place[1],
                        strength.fill_place[0],
                        strength.fill_place[1],
                        strength.alpha,
                        strength.fill_step,
                        strength.words_place[0],
                        strength.words_place[1],
                        strength.colors.join(",")
                    )
                })
                .unwrap_or_default(),
        ]);
    }
    table(
        &mut out,
        &[
            "edit look",
            "body",
            "end",
            "text offset",
            "rounded",
            "strength",
        ],
        &rows,
    );

    out.push_str(
        r###"## Sprites, pictures and figures

Every `sprites` entry has its source `file` (gfx library number), `graphic` (resource id),
`transparent` (`black` or `none`), `states` (named cut rectangles such as `hover`, `pressed`,
`on`, `off`), optional `frames` (`count`, `step`, `ticks`: animation strip, source step per
frame) and optional `slices = [left, top, right, bottom]` for nine-part resizing. `cuts` holds
one cut per state (`normal` plus every state name): `image` (path relative to this folder),
`rect` (first frame rectangle inside `image`), `source_rect` (first frame rectangle in the
original game graphic), `frame_step` (offset to the next frame inside `image`) and
`source_frame_step` (offset in the original graphic). In one-file-per-part mode the first
frame starts at `[0, 0, width, height]`; a sprite with frames is a horizontal strip and
`frame_step` is `[width, 0]`. In one-sheet-per-graphic mode the PNG is the whole source
graphic and `rect`/`frame_step` keep source coordinates. A frame outside `0..count` draws
nothing.

### Nine-part sprites (`slices`)

A sprite with `slices = [left, top, right, bottom]` resizes as a nine-part frame when an
`image`, `button` or `toggle` draws it. The destination rectangle is the element's resolved
`rect` (so `width`, `height` and `grow` still apply); the source rectangle is the sprite's
chosen state cut, with any frame offset added. If the destination width and height equal the
source width and height, draw the single source rectangle as usual. Otherwise draw it in this
exact order (each part copies its source rectangle at its native size; it is not scaled):

1. Clamp the slices to the source and destination:
   `left = clamp(slices[0], 0, min(src_w, dst_w))`,
   `right = clamp(slices[2], 0, min(src_w - left, dst_w - left))`,
   `top = clamp(slices[1], 0, min(src_h, dst_h))`,
   `bottom = clamp(slices[3], 0, min(src_h - top, dst_h - top))`.
   Then `middle_w = src_w - left - right`, `middle_h = src_h - top - bottom`,
   `dest_middle_w = dst_w - left - right`, `dest_middle_h = dst_h - top - bottom`.
2. Corners stay at their native size: top-left source `[sx, sy, left, top]` at `(x, y)`;
   top-right `[sx + src_w - right, sy, right, top]` at `(x + dst_w - right, y)`;
   bottom-left `[sx, sy + src_h - bottom, left, bottom]` at `(x, y + dst_h - bottom)`;
   bottom-right `[sx + src_w - right, sy + src_h - bottom, right, bottom]` at
   `(x + dst_w - right, y + dst_h - bottom)`.
3. Top and bottom edges repeat across the middle: start `dx = left`; while
   `dx < left + dest_middle_w`, take `w = min(middle_w, left + dest_middle_w - dx)`, copy
   source `[sx + left, sy, w, top]` to `(x + dx, y)` and
   `[sx + left, sy + src_h - bottom, w, bottom]` to `(x + dx, y + dst_h - bottom)`, then
   `dx += w`.
4. Left and right edges repeat down the middle: start `dy = top`; while
   `dy < top + dest_middle_h`, take `h = min(middle_h, top + dest_middle_h - dy)`, copy
   source `[sx, sy + top, left, h]` to `(x, y + dy)` and
   `[sx + src_w - right, sy + top, right, h]` to `(x + dst_w - right, y + dy)`, then
   `dy += h`.
5. The center repeats in both directions: for each `dy` and `h` as in step 4, start
   `dx = left`; while `dx < left + dest_middle_w`, take
   `w = min(middle_w, left + dest_middle_w - dx)`, copy source
   `[sx + left, sy + top, w, h]` to `(x + dx, y + dy)`, then `dx += w`.

Skip any part whose source or destination width or height is zero. All arithmetic is whole
pixels. A `picture` element draws its sprite cut without nine-part resizing.

Small picture-free example: source rectangle `[0, 0, 6, 4]`, `slices = [2, 1, 2, 1]`,
destination rectangle `(0, 0, 10, 6)`. Clamped slices are `left = 2`, `right = 2`, `top = 1`,
`bottom = 1`; `middle_w = 2`, `middle_h = 2`, `dest_middle_w = 6`, `dest_middle_h = 4`.
The corners are source `[0, 0, 2, 1]` at `(0, 0)`, `[4, 0, 2, 1]` at `(8, 0)`,
`[0, 3, 2, 1]` at `(0, 5)` and `[4, 3, 2, 1]` at `(8, 5)`. The top edge copies `[2, 0, 2, 1]`
at x `2`, `4` and `6`; the bottom edge copies `[2, 3, 2, 1]` at the same x values and y `5`;
the left edge copies `[0, 1, 2, 2]` at y `1` and `3`; the right edge copies `[4, 1, 2, 2]`
at x `8` and y `1` and `3`; the center copies `[2, 1, 2, 2]` at `(2, 1)`, `(4, 1)`, `(6, 1)`,
`(2, 3)`, `(4, 3)` and `(6, 3)`. A `tile` image repeats its sprite across the rect.

Editor template parts are saved only in the project and are not part of this client export.

### Numeric pictures

A `picture` value is either a sprite key (draw that sprite, using `state` and `frame` if it has
frames) or a number naming a game graphic. A numeric picture resolves through the element's
`picture_kind`, a rule in `theme.picture_kind` (default key `item-icon` when absent). Each rule
gives `graphic` (game library `gfxNNN`), the resource formula
`resource = value * multiply + add`, `frames` and optional `frame_width`, optional source
`crop = [x, y, width, height]`, and optional `anchor`, `view`, `fit`, `trim_step`, `trim_every`
and `trim_steps` for anchored previews.

The export always writes the pictures used by the sample values and previews to `pictures/`.
To draw any other numeric picture number: find its rule, load `gfxNNN` resource
`value * multiply + add` from the player's game graphics, skip pure black as transparent, and
take frame `frame` (element `frame`, default 0; out of `0..frames` draws nothing) from the
rule's source crop at x `crop.x + frame * frame_width` (default frame width is the crop width or
bitmap width). Alternatively, make an export with the "Include item, spell and NPC pictures"
option checked: the project's item, spell and NPC pictures are then written to `pictures/` as
`<picture-kind>-<number>.png` and listed in `pictures`. Place it with `align` (`top-left`, or `center` inside `rect`).
If the rule has `anchor`, place the frame centered at `anchor` relative to the element rect's
top-left; with `fit = [max_width, max_height]`, clamp the top at 0, crop a taller frame to
`max_height` starting `trim_step` lower for each full `trim_every` pixels of excess up to
`trim_steps`, and crop a wider frame equally on both sides to `max_width`. If the rule has
`view = [width, height]`, clip the anchored frame to that view rectangle from the element rect's
top-left.

Rules in this export:

"###,
    );

    if !model.theme.picture_kind.is_empty() {
        let rows: Vec<Vec<String>> = model
            .theme
            .picture_kind
            .iter()
            .map(|(key, rule)| {
                vec![
                    key.clone(),
                    format!("gfx{:03}", rule.graphic),
                    format!("value * {} + {}", rule.multiply, rule.add),
                    rule.frames.to_string(),
                    rule.frame_width
                        .map_or_else(String::new, |value| value.to_string()),
                    opt_rect(rule.crop),
                    opt_pair(rule.anchor),
                    opt_pair(rule.view),
                    opt_pair(rule.fit),
                    format!(
                        "{}, {}, {}",
                        rule.trim_step, rule.trim_every, rule.trim_steps
                    ),
                ]
            })
            .collect();
        table(
            &mut out,
            &[
                "picture kind",
                "graphic",
                "resource formula",
                "frames",
                "frame width",
                "crop",
                "anchor",
                "view",
                "fit",
                "trim step/every/steps",
            ],
            &rows,
        );
    }
    out.push_str(
        "Figures are not a `picture_kind` rule. A `figure` value is rendered from the character \
graphics (the client's doll and head sprites) as one 68x84 transparent frame at the element \
rect, using `direction` (number or value) and `pose`. A sample figure entry in `pictures` has \
`value` naming the figure value and `figure` giving the sample appearance: `gender` 0 male or 1 \
female, `skin`, `hair_style`, `hair_color` and `direction` 0 down, 1 left, 2 up, 3 right.\n\n\
The pictures used by the sample values and previews are always listed in `pictures` \
(`gui.json` key `pictures`, XML `pictures` entries) and written to `pictures/*.png`; with the \
\"Include item, spell and NPC pictures\" option, every item, spell and NPC picture from the \
project records is listed and written too. Each entry has `key`, `kind` (the `picture_kind` \
rule key, or `figure`), `number`, `name`, `value` (figure value key or null), `file`, \
`resource`, `image`, `rect` (first frame in `image`), `frame_step` (next frame offset in \
`image`), `frame_count`, `transparent` and `figure`. `image` is null when the source graphic was \
unavailable. Resolve any picture number that is not listed with the rule above.\n\n",
    );
    if !model.pictures.is_empty() {
        out.push_str("Exported pictures in this folder:\n\n");
        let mut rows = Vec::new();
        for picture in model.pictures.values() {
            let source = match (picture.file, picture.resource) {
                (Some(file), Some(resource)) => format!("gfx{file:03}#{resource}"),
                _ => picture
                    .value
                    .clone()
                    .map(|value| format!("figure:{value}"))
                    .unwrap_or_default(),
            };
            rows.push(vec![
                picture.key.clone(),
                picture.kind.clone(),
                picture.number.to_string(),
                source,
                picture.image.clone().unwrap_or_default(),
                format!(
                    "[{}, {}, {}, {}]",
                    picture.rect[0], picture.rect[1], picture.rect[2], picture.rect[3]
                ),
                format!("[{}, {}]", picture.frame_step[0], picture.frame_step[1]),
                picture.frame_count.to_string(),
            ]);
        }
        table(
            &mut out,
            &[
                "picture",
                "kind",
                "number",
                "source",
                "image",
                "rect",
                "frame step",
                "frames",
            ],
            &rows,
        );
    }

    out.push_str(r###"## Exact layout and drawing rules

These rules resolve details that are easy to get wrong by one pixel. All divisions are whole
numbers truncating toward zero unless `f64` is named; final offsets are whole pixels.

### Position, shift, follow and clipping

- An element starts at its parent origin plus `rect.xy` plus its shift offset. A root element
  uses the screen origin: first matching layout rect, or `screen.rect`, or the screen `follow`
  position when present. `shift` adds `(value - from) * x` and `(value - from) * y` for every
  rule, using number lookup (falling back to `from`). Example: `{ value = "drag.item_offset_x",
  from = 0, x = 1, y = 0 }` with value -12 moves the element 12 pixels left.
- `follow` replaces the base position for `what = "pointer"`, `"tile"`, `"part"`, `"entry"`,
  `"player"` or `"npc"`. `pointer`, `tile`, `player` and `npc` read the runtime pointer/tile
  when supplied; otherwise try the `keys` pairs in order (for example `pointer.x`/`pointer.y`,
  `drag.x`/`drag.y`, `mouse.x`/`mouse.y`; `tile.screen_x`/`tile.screen_y`,
  `main.tile_cursor_x`/`main.tile_cursor_y`, `tile.x`/`tile.y`; `player.x`/`player.y`;
  `npc.x`/`npc.y`). `part` and `entry` use the origin of the hovered element, part or list
  entry, or the `keys` fallback. Add `offset` (default `[0, 0]`). If `flip = [fx, fy]` and
  `x + width > fx`, set `x = fx - width`; likewise y. If `inside = [ix, iy, iw, ih]`, clamp x to
  `ix..max(ix, ix + iw - width)` and y to `iy..max(iy, iy + ih - height)`. Shift is still added
  after follow. Example: a 34x32 tooltip with `flip = [630, 83]` at x 620 moves to x 596; a
  50x102 picture inside `[0, 0, 640, 480]` at x 620 clamps to x 590.
- An element's `clip = [x, y, w, h]` is relative to its parent origin; children inherit it.
  Intersect clips with `x = max(x1, x2)`, `y = max(y1, y2)`, `width = max(0,
  min(x1 + w1, x2 + w2) - x)` and height likewise. A zero width or height clips everything;
  list children use the list clip and their entry origin.
- If a look sets `width` or `height`, the resolved rect changes before drawing and before
  follow/clip placement. `grow: true` uses the rect height for a sliced background. A frame
  outside `0..frame_count` draws nothing.

### Lists, places, spans and cell heights

- A list reads rows from `source` (a list value). `rows` defaults to the row count and `columns`
  to 1; `cell = [width, height]` defaults to `[0, 0]`. `places` is used only when it has an entry
  for the exact row count (string key such as `"3"`): entries are placed at those `[x, y]`
  positions up to `max(places.length, rows * columns)` entries, ignoring scroll. Otherwise the
  visible window is `rows * columns` entries starting at `scroll * columns`, with
  `scroll = max(0, <screen>.scroll)` and scroll clamped to `0..max(0, count - rows)`.
- `flow: down` (default) fills columns top to bottom; with `cell_height` present, each column
  has its own running y starting at 0 and advancing by that entry's height (fixed number, or a
  value looked up first in the row as `item.height`/`height`, then globally, falling back to
  `cell[1]`). Without `cell_height`, entry `slot` goes to column `slot / visible_rows` (or `slot
  % columns` when visible rows is 0) and row `slot % visible_rows`. `flow: right` fills rows left
  to right: `column = slot % columns`, `row = slot / columns`, at
  `(column * cell_width, row * cell_height)`.
- `flow: inventory` places entries by `item.column` and `item.row` when both are numbers
  (otherwise by slot index from the top row); rows outside `scroll .. scroll + visible_rows` are
  skipped; position is `(column * cell_width, (row - scroll) * cell_height)`. With `span =
  { columns = "item.columns", rows = "item.rows" }`, an entry's click area is multiplied by
  those values (at least 1); `item.column` and `item.row` supply missing fields, and every row
  gets `item.index`, `item.hovered` (`list#index`) and `item.selected` (default false). Example:
  16 items in a 16-column, 4-row grid with cell 26x26 place item 5 at `(4 * 26, 0) = (104, 0)`;
  at scroll 1 an item with `item.row = 2` appears at y `(2 - 1) * 26 = 26`.
- A list may name `sprite` for a background picture. Without `tile`, draw the sprite cut once
  at the list origin (its resolved top-left after shift and follow) at the cut's size. With
  `tile: true`, draw it centered in every grid cell before drawing any entries: `rows` cells down
  (default 0), `columns` cells across (default 1), `cell = [cell_w, cell_h]` (default the list
  rect size); each copy's top-left is `list_x + column * cell_w + floor((cell_w - sprite_w) /
  2)` and `list_y + row * cell_h + floor((cell_h - sprite_h) / 2)`, row by row. Copies use the
  list's `alpha`, the list's clip (inherited and own) applies to each copy, and they have no
  hover state, frame 0 and no nine-part slices (`slices` is ignored). Cell pictures never add
  click areas themselves.
- A list with `item.link = true` and label text starting with `*` hides the marker. An empty
  label draws nothing; empty lines after newlines are skipped when there is no wrap; wrapped
  empty lines keep their step.

### Bars, scrollbars, sliders and edits

- A bar background sprite draws first at the element rect with element alpha. `max` defaults
  to 100, `length` to rect width. Drawn length is `whole(length * value / max)` clamped to
  `0..length` (0 when max <= 0). With `segments > 0`, `step = max(length / segments, 1.0)` and
  drawn length becomes `floor(drawn / step) * step`. Example: length 107, value 50, max 100 ->
  53; with 20 segments `step = 5.35`, `floor(53 / 5.35) = 9`, so 45 pixels draw. `bar_colors`
  uses `percent = whole(value * 100 / max)` (0 when max <= 0) and the first band with
  `percent < below` wins. Direction geometry: right from x with drawn width, left from
  `x + length - drawn`, up from `y + length - drawn` with drawn height, down from y; sprite
  bars clip the source rect to the drawn size.
- Scrollbar thumb offset when no `position` look is given is `whole(travel * top / (count -
  visible))` as `f64` truncated toward zero, with `top` clamped to `0..max(0, count - visible)`;
  it is 0 when `count <= visible`, `visible = 0` or `travel <= 0`. Example: travel 50, 20
  entries, 5 visible, scroll 3 -> `whole(50 * 3 / 15) = 10`. A `position` look overrides the
  formula. Dragging sets offset to `clamp(pointer_y - grab_offset - parent_y - thumb.rect[1],
  0, travel)` and sets `<screen>.scroll = whole(offset * max_top / travel)` (0 when travel or
  max_top is 0), writing the same offset to a `position` value. Parts draw in order up, down,
  thumb; part ids are `bar#up`, `bar#down`, `bar#thumb`; each part's `hit` defaults to `rect`
  and the thumb hit follows the offset. An arrow press repeats after `repeat` delay ticks and
  then every tick while held.
- Slider knob offset = `whole((value - min) / (max - min) * travel)` as `f64` truncated toward
  zero, or 0 when `max <= min`. Example: min 0, max 107, value 30, travel 107 -> 30; min 1, max
  100, value 26, travel 107 -> `whole(25 / 99 * 107) = 27`. Dragging clamps
  `pointer_x - grab_offset - parent_x - knob.rect[0]` to `0..travel` and sets value
  `min + whole(offset * (max - min) / travel)`. The amount slider also sets `game.amount_text` to
  `whole(offset * (max_amount - 1) / travel) + 1` (clamped to at least 1); typing an amount sets
  `game.amount_slider_offset` to `clamp((amount - 1) * 107 / (max - 1), 0, 107)` (the track is
  107 pixels).
- Edit frames and strength meters follow `theme.edit_look` as described above; no sprite
  rectangles are hardcoded in the format. Edit text draws at `text_offset` from the box origin
  with width `rect.width - 8`. Strength word is centered at `width + words_place[0],
  words_place[1]`; strength sprites use the look's offsets, alpha and `fill_step`.
- Edit typing: `max_length` defaults to 64; `multiline` allows newlines; `spaces` is `any`,
  `single` (no leading/double spaces) or `none`; `filter` is `any` (any non-control character),
  `letters`/`name` (ASCII letters), `digits` (digits), `letters-digits` (alphanumeric),
  `password` (alphanumeric plus `# $ % & ! _ + - * ^ @`), `email` (that set plus `.`) or
  `amount` (digits). Amount/digit edits clamp the parsed whole number to `max` after each
  character. `letter_case` applies to the whole text after typing (`first-upper` folds only the
  first character; `name` uppercases the first letter and keeps at most two capitals in a row
  and after a space). Escape resets a focused amount edit to its `min` (or 1 when absent) and
  clears other edits; when already empty it closes the topmost window. Tab/Shift+Tab cycles
  visible edits in screen/layer order; Backspace removes the last character; Enter inserts a
  newline in multiline edits and closes a message box otherwise.

## Element kinds

Common fields on every element: `id` (unique in its screen), `name`, `kind`, `parent`,
`hidden`, `in_front`, `rect`, `hit`, `hover_hit`, `hit_shape`, `when`, `shift`, `action`,
`right_action`, `double_action`, `hint`, `tooltip` (`{ screen, at, flip }`), `sound`, `drag`,
`drop` (`[{ kind, action }]`), `anchor`, `clip`, `follow`, `width`, `height`, `alpha`, `tile`,
`cases`, and the kind's own fields. `hint` names a message shown in the status bar; `sound`
names an entry of `sounds`; `drop` lists accepted drags. `follow` (`what`, `keys`, `offset`,
`inside`, `flip`) places an element at the pointer, hovered part, list entry or map object and
keeps it inside `inside`.

| kind | fields and rule |
|---|---|
| `image` | Draws `sprite` in `state` (a state name or a value) and `frame` (number or value). `alpha` is the blend level; `tile` repeats the sprite; `grow: true` lets a background grow with a list. Without `state`, a hovered element uses the sprite's `hover` state, and a pressed element uses `pressed` when those states exist. |
| `fill` | Fills `rect` with `color` and `alpha`. |
| `button` | A clickable image: `sprite` with states, `action`, `caption` text. Hover/pressed states work like `image`. |
| `area` | A click area only: `action` and `hint`; draws nothing. |
| `label` | Draws `text` template in `style` with overrides `color`, `size`, `underline`, `bold` and `alpha`. `align` is `left`, `center` or `right`; `wrap`, `line_height` and `max_lines` control line layout. |
| `edit` | A text box: `value`, `style`, `max_length`, `filter`, `letter_case`, `password`, `multiline`, `editable`, `lines`, `look`, `border`, `background`, `strength`, `spaces`, `min`, `max`, `alpha`. Drawing follows `theme.edit_look`; typing follows the input rules. |
| `list` | Repeats its child elements for each entry of `source`. `rows`, `columns`, `cell = [width, height]`, `flow` (`down`, `right`, `inventory`), `places`, `cell_height`, `span` and `grow` control placement. `sprite` with `tile = true` draws a background picture centered in every grid cell before the entries; without `tile` it draws once at the list origin. Inside, values start with `item.`. |
| `scrollbar` | Draws/tests `up`, `down`, `thumb` parts (`rect`, optional `hit`, `sprite`, `action`) over `travel` pixels; scrolls `target` (list, label or edit); `step` and `repeat` control held repeats; `position` is the thumb offset number or value reference. |
| `slider` | Draws a `knob` (`rect`, optional `hit`, `sprite`) traveling `travel` pixels between `min` and `max` for `value`. |
| `bar` | Value bar: `value`, `max` (default 100), `length` (default rect width), `direction` (`right`, `left`, `up`, `down`), optional `sprite` or `color`, `bar_background`, `alpha`, `bar_colors` bands, `segments`. |
| `picture` | A graphic chosen by `value`: a sprite key or a numeric `picture_kind` picture. For sprites `state`/`frame` apply; `align` is `top-left` or `center`; `alpha` is the blend level. |
| `toggle` | Two-state sprite: `value` selects the `on` or `off` state of `sprite`; `action` runs on click. |
| `figure` | Live character/NPC drawing: `value` (figure value), `direction` (number or value) and `pose` (standing, walking, attacking, ...). |
| `group` | Parent only for a shared `when` or place; draws nothing. |
| `special` | A named drawing rule with its own chapter and `settings` map; see Specials below. |

## Specials

Specials are the last resort for drawing the interface does in code. Their `settings` map holds
the exact numbers and keys for that rule; a reader that does not implement a special can draw a
placeholder rectangle. Allowed special names are `credits-scroll`, `hair-styles`, `map-view`,
`minimap`, `speech-balloon`, `damage-number`, `captcha-picture` and `document-picture`.

| special | rule |
|---|---|
| `credits-scroll` | Scrolls credit rows from `settings.source` (each row has `item.text`, `item.style`, `item.y`) using `settings.styles`, `name_indent`, `start_y`, `top_y`, `step`, `line_height` and delays. |
| `hair-styles` | Character hair chooser grid: `settings` gives columns/pitch, face/head sheet (`file`, `graphic`), male/female hair libraries, style/color ranges and surfaces. |
| `map-view` | A hole for the live map scene behind the interface: `settings.clip`/`view`, `settings.fill`, tile cursor and path marker formulas. |
| `minimap` | Radar or full-map overlay: `settings.style`, `settings.values`, `radius`, `origins`, `tile_sprite_sheet`, icon sheets and grid rules. |
| `speech-balloon` | Rounded balloon with a tail and up to six wrapped lines over a player or NPC: `settings.values`, `wrap`, `styles`, `sender_name`, `body_text_color`. |
| `damage-number` | Damage digits and misses rising over players/NPCs: `settings.sheet`, `digit`, `miss`, `player`, `npc`. |
| `captcha-picture` | Captcha letters over noise: `settings` gives frame/answer/letter-offset values, noise rows, sway and decoy rules, transparent key, sizes and pitches. |
| `document-picture` | Visual document picture (library 26) in a rect with scroll arrows: `settings` gives graphic, image size, scroll values, arrow rects/timings, frame offsets and transparent key. |

The exact keys and formulas for every special used in this export are in the table below; follow
those numbers rather than guessing. `credits-scroll` rows with style `n` or `s` are indented by
`name_indent`; `credits-scroll` default style when unmapped is `dialog`. `map-view` fills its
view with `settings.fill`; `hair-styles` cells are `31 x 32` with head+neck from the figure head
sheet; `damage-number` digits use whole-pixel offsets from the named positions; `captcha-picture`
draws `noise_rows` rows in `noise_width x noise_height`, letters `33 x 37` at the pitched
offsets, and `document-picture` scrolls by 16-pixel steps in the named view rect.

"###);

    let mut used_specials: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (screen_key, screen) in &model.screens {
        for element in &screen.elements {
            if let Some(name) = element.special.as_deref() {
                used_specials
                    .entry(name.to_owned())
                    .or_default()
                    .push(format!("{screen_key}/{}", element.id));
            }
        }
    }
    if !used_specials.is_empty() {
        out.push_str("Specials in this export and their settings keys:\n\n");
        out.push_str("| special | used by | settings |\n|---|---|---|\n");
        for (name, users) in &used_specials {
            let mut settings = Vec::new();
            for screen in model.screens.values() {
                for element in &screen.elements {
                    if element.special.as_deref() == Some(name.as_str())
                        && let Some(map) = &element.settings
                    {
                        for key in map.keys() {
                            if !settings.contains(key) {
                                settings.push(key.clone());
                            }
                        }
                    }
                }
            }
            let _ = writeln!(
                out,
                "| `{name}` | {} | {} |",
                escape_cell(&users.join(", ")),
                escape_cell(&settings.join(", "))
            );
        }
        out.push('\n');
    }

    out.push_str(r###"## Actions and effects

Each action in `actions` has `key`, `name`, `description` (one plain sentence for a game
designer), optional `details` with the exact rule, limits and source for a client writer
(not shown on screen), `opens`, `closes`, `messages` and an `effects` list in file order. An action without effects only emits an event (`action` key,
source `screen`, `element` and clicked list `entry`) for the application or server connection to
handle. The `description` explains the intended game/server meaning and is what a client may
show with the last action; the `details` is reference text only; the `effects` are the
visible local state changes. Every effect optionally has a `when` condition list tested against
the state **before any** effect of that action runs, so two branches of one switch cannot fire
after each other; then effects run in order.

| effect | fields | result |
|---|---|---|
| `open` | `screen`, optional `page` | Opens a screen without duplicates, closes every screen in its `closes` list, gives newly opened screens their first page and scroll 0, and sets `page` when given. |
| `close` | optional `screen` | Closes that screen; without `screen` closes the triggering screen. |
| `page` | `screen`, `page` | Sets `<screen>.page`. |
| `set` | `value`, `literal` or `value_from`, numeric `multiply`/`add`, optional `base`/`base_multiply`/`max_from` | Writes a literal or the named source value. `value_from` can be `item.index`, `element.index`, `element.suffix` (the number after the last `-` in the element id) or a value key; numbers are `source * multiply + add + lookup(base) * base_multiply`; `max_from` skips when the result exceeds that value. |
| `toggle` | `value` | Flips a flag or 0/1; a missing value becomes true. |
| `step` | `value`, `by` (default 1), `min`, `max`, `wrap` (default false) | Adds `by`, clamps to min/max, or wraps inside `min..=max` with a non-negative remainder when `wrap` is true. Example: min 0, max 2, value 2, by 1, wrap -> 0. |
| `focus` | optional `element` | Focuses that edit; null clears focus. |
| `message` | `message` | Shows the named status message with its category prefix. |
| `sound` | `sound` | Plays the named client sound. |
| `select` | `list` | Marks the clicked entry `item.selected = true` and clears the other entries, finding a list by element id or source value key. |
| `keypad` | `operation` (`select`, `space`, `delete`), `value`, optional `column`, `row`, `max_length` | Applies the six-by-six password-grid keypad to the masked password value. `select` appends the key at `(column, row)` from `abcdefghijklmnopqrstuvwxyz0123456789` (row 0-5, column 0-5, clamped), `space` appends a space, `delete` removes the last character; `max_length` defaults to 16; the value becomes `*` repeated for each character. |
| `type` | `element`, `text` | Appends `text` to the named edit element using its filter, spaces, maximum length, amount clamp and letter-case rules. |

Effects never contain code, expressions, random numbers or network logic: those stay in the
application or the server. `set`, `page`, `step`, `toggle` and `select` emit `changed`;
open/close emit `opened`/`closed`; focus, message and sound emit their own events.

### Actions

"###);

    let mut rows = Vec::new();
    for action in model.actions.values() {
        let effects: Vec<String> = action.effects.iter().map(effect_summary).collect();
        rows.push(vec![
            action.key.clone(),
            action.name.clone(),
            action.description.clone(),
            action.opens.join(", "),
            action.closes.join(", "),
            action.messages.join(", "),
            effects.join("; "),
        ]);
    }
    table(
        &mut out,
        &[
            "action",
            "name",
            "description",
            "opens",
            "closes",
            "messages",
            "effects",
        ],
        &rows,
    );

    out.push_str(
        r###"## Messages, texts, sounds and status bar

A status bar message is shown at the bottom of the screen at `(99, 455)` using the `bottom-bar`
theme style when defined. An element's `hint` names a message, and actions list the messages
they show. Every message in `messages` has a `key`, `name`, `trigger` (`hover`, `click`, `key`,
`map`, `server` or `time`), optional `on` map object (`door`, `chest`, `npc`, `item`, `player`,
`warp`, `board`, `chair`, `tile`), optional `when` conditions, optional `category`, `text`
template, `text_resolved` words, `hold` and `fixed`. A message with a `when` list whose
conditions are false displays nothing. When a category exists its label is shown in front as
`[ Category Label ] Text`; `message.text_resolved` already has `{text:...}` names replaced by
the project's words while value placeholders remain for the client to fill. `hold: true` keeps
later messages away for two ticks; a shown message stays for ten ticks, sets
`main.status_line` and `main.status_message_visible = true`, and clears both when it expires.
`fixed: true` marks words fixed in the client's code. Hovering a new `hint` shows its message;
hovering nothing clears the status bar.

All interface words are in `texts`: each `text` entry has `key`, `table` (the string table
number), `line` (the line in that table) and `text` (the words). Message and category templates
use `{text:Name}` to point into this table. The tables below list every message, category, sound
and text in this export.

### Messages

"###,
    );

    let mut rows = Vec::new();
    for message in model.messages.messages.values() {
        rows.push(vec![
            message.key.clone(),
            message.name.clone(),
            format!("{:?}", message.trigger).to_ascii_lowercase(),
            message.on.clone().unwrap_or_default(),
            message.category.clone().unwrap_or_default(),
            message.text_resolved.clone(),
        ]);
    }
    table(
        &mut out,
        &["message", "name", "trigger", "on", "category", "words"],
        &rows,
    );

    out.push_str("### Message categories\n\n");
    let mut rows = Vec::new();
    for category in model.messages.categories.values() {
        rows.push(vec![
            category.key.clone(),
            category.label.clone(),
            category.label_resolved.clone(),
        ]);
    }
    table(&mut out, &["category", "label", "resolved"], &rows);

    out.push_str("### Sounds\n\n");
    let mut rows = Vec::new();
    for sound in model.sounds.values() {
        rows.push(vec![
            sound.key.clone(),
            sound.name.clone(),
            sound.number.to_string(),
        ]);
    }
    table(&mut out, &["sound", "name", "number"], &rows);

    out.push_str("### Texts\n\n");
    let mut rows = Vec::new();
    for text in model.texts.values() {
        rows.push(vec![
            text.key.clone(),
            text.table.to_string(),
            text.line.to_string(),
            text.text.clone().unwrap_or_default(),
        ]);
    }
    table(&mut out, &["text", "table", "line", "words"], &rows);

    out.push_str(
        r###"## Client behaviors and input rules

The data describes the interface; the client supplies the input loop and timing. These are the
shared behaviors every screen expects:

- **Hit testing.** Walk open screens in reverse draw order (highest layer first, later open
  screen first on ties), and within a screen test click areas in reverse array order, including
  `in_front` items first. The first area containing the pointer wins. Polygon `hit_shape` includes
  its edges. Hover uses `hover_hit` when present (except list entries and scrollbar/slider
  parts); clicks use `hit`, otherwise `rect`. Hover ids are `element` for a normal part,
  `list#index` for list entries, `bar#up`/`bar#down`/`bar#thumb` for scrollbar parts and
  `slider#knob` for a slider knob. A hovered element uses its sprite `hover` state when present;
  a pressed element uses `pressed`.
- **Pointer move.** Clear pressed, update hover, and only when hover changes update the active
  tooltip (`tooltip = { screen, at, flip }`) and status message; moving off everything clears
  them. Tooltip screens are popups drawn in layer order while hovered; `follow` and `shift`
  place them.
- **Clicks.** Left press sets pressed and starts the matching gesture: click an edit to focus
  it; scrollbar thumb starts thumb drag; slider knob starts knob drag; scrollbar arrow fires its
  action immediately and repeats after `repeat` ticks then every tick while held; otherwise fire
  `sound`, start window drag for `drag = "window"`, start item/spell/skill drag for those drag
  kinds, and fire `action` (passing the clicked list entry to `select`). Right click on an edit
  is ignored; elsewhere it runs `right_action` (or `action`) and starts an item/spell/skill drag
  when applicable. Double click runs `double_action` (or `action`). Dropping an item drag onto a
  `drop` rule with kind `item` or `gold`, spell onto `spell`, or skill onto `skill` runs that
  rule's action with the target `entry`.
- **Window drag.** Dragging a `drag = "window"` element moves its screen; clamp the new top-left
  to the first matching layout's `draggable` or the screen's `draggable` rectangle
  `[min_x, min_y, max_x, max_y]` (when `max_x < min_x` clamp to `min_x`, likewise y). Layout
  rects move by the same offset. Example: `[10, 8, 346, 19]` keeps x in 10..=346, y 8..=19.
- **Wheel.** Scrolling uses the wheel sign, one row per event: try the active tooltip first,
  then open screens from highest layer to lowest; skip screens with `wheel: false` unless they
  are the active tooltip. A candidate must be visible, contain the pointer in its layout/screen
  rect, and have a scrollbar target (or first list); clamp `<screen>.scroll` to
  `0..max(0, rows - visible)` and update scrollbar offsets.
- **Keys and focus.** Edits accept typing with `filter`, `spaces`, `letter_case`, `max_length`,
  `password` masking and amount `min`/`max`; see the edit rules above. Tab/Shift+Tab moves focus
  through visible edits; Backspace removes the last character; Enter inserts a newline in a
  multiline edit and closes a message box otherwise; Escape clears the focused edit first
  (amount reset to min/1) and otherwise closes the topmost window/box/popup. Clicking an edit
  focuses it. An edit's `password` draws `*` per character; `strength` shows the score word.
- **Ticks.** Scrollbar arrow repeats, status-message expiry/hold, tooltip lifetime and special
  animations use a tick supplied by the client's timer; the data itself has no clock. `select`
  marks the clicked list row; `focus`, `message` and `sound` update their own state; `open`,
  `close`, `page`, `set`, `step`, `toggle` update values/screens as documented.
- **Previews and samples.** `screen.previews` are example states for designers and tools; a
  client ignores them when it has real game state. `screen.sample` is the main preview's values
  and open list for a quick first look. A `preview` without `open` uses the screen's `behind`
  surroundings; `sample.open` is the main preview's open list or the screen's `behind`.

## Server responsibilities

This export is the interface layout and behavior, not the game protocol. The server (or the
application's network/game layer) is responsible for:

- account login/creation/reset and password recovery answers; the server decides when to open
  `character-select`, `main`, or a message box;
- character slots and names, entering the map, player position/movement, NPCs, items on the
  ground and in containers, chat and player lists;
- item, spell, skill, class, shop, locker, bank, chest, trade, crafting, guild, quest, dialog,
  board and news contents, prices, counts, levels and result messages;
- validating actions such as login, character create/delete, shop buy/sell/craft, item use,
  skill/spell use, trade, guild, quest and chat requests, and sending the resulting state and
  `messages`/`server` status text back to the client;
- persistence, permissions, anti-cheat, timers that depend on wall-clock time, random choices
  (for example random menu artwork or captcha letters) and sound playback from the player's own
  audio files (the export only lists `sounds` keys and numbers).

Actions with no `effects` are requests or application events: emit an `action` event carrying
the action key, source screen, element and list entry when clicked, then let the game/server
layer send the packet or perform the operation. Actions with `effects` have only local visible
effects (opening/closing screens, paging, setting values, focus, status message, sound);
everything else is described in `values` descriptions and the action `description` as a guide
to the server data. String tables, message words, categories and labels are already included
for rendering; server-provided dynamic text (player names, item names, chat lines, list rows)
comes in the runtime values and lists.

## Screen sample and previews

Every screen has a `sample` with `preview` (its `main` preview name, or the first preview when
none is marked main; null when the screen has no previews), `open` (the screens drawn beneath
it when opened alone: the main preview's `open` list, or the screen's `behind` surroundings
when that list is empty) and `values` (the main preview's values). To open a screen for a quick
first look, start from shared value samples, overlay `screen.sample.values`, and open
`screen.sample.open` plus the screen itself sorted by layer. `previews` are example states (with
optional `hover`/`hovers`, `pressed`, `focused`, `open` and `values`) used for design and
comparison; each screen may mark one preview `main`. Previews are omitted when the export was
created without them.

## Screens in this export

"###,
    );

    let mut rows = Vec::new();
    for screen in model.screens.values() {
        rows.push(vec![
            screen.key.clone(),
            screen.name.clone(),
            format!("{:?}", screen.kind).to_ascii_lowercase(),
            screen.layer.to_string(),
            screen.elements.len().to_string(),
            screen.sample.preview.clone().unwrap_or_default(),
            screen.previews.len().to_string(),
        ]);
    }
    table(
        &mut out,
        &[
            "screen",
            "name",
            "kind",
            "layer",
            "elements",
            "sample preview",
            "previews",
        ],
        &rows,
    );

    out.push_str(
        r###"## A small pseudo-code reader

```
read export (gui.json, or gui/shared.xml plus each gui/*.xml)
state = sample values from values, then preview values (or screen.sample.values)
open = preview open screens (or screen.sample.open + the screen)
draw = []
for screen in open sorted by layer:
  if not holds(screen.when, state): continue
  rect = first layout whose when holds, else screen.rect
  for element in screen.elements:
    if element has no parent and not in a list:
      draw_element(element, rect.xy, state)
for item in draw: paint(item)

draw_element(element, origin, state):
  if not holds(element.when, state) or element.hidden: return
  resolved = element; first case whose when holds overwrites its fields
  resolve width/height and look fields
  pos = origin + resolved.rect.xy
  if resolved.follow: place at pointer/part/entry/object, keep inside inside
  apply shift rules to pos
  draw the kind (sprite, fill, text, edit, list, scrollbar, slider, bar, picture, ...)
  if kind == list: for each visible entry (top = screen.scroll, flow/cell/places):
      with item.* values: for each child element: draw_element(child, entry_xy, state)
  clip drawing to resolved.clip when present
  record hit areas: rect/hit/shape with action, hint, tooltip, sound, drag, drop
```

## Element fields reference

All common fields are written on every element. Optional kind fields appear when they apply;
defaults (alpha 255, left/top-left alignment, line height 16, down flow, bar max 100 and length
= rect width, direction right, editor-only `accept` omitted) are written into the export. The
JSON field `bar_background` is the bar's background sprite; `background` on an edit is its
background flag; `bar_colors` is the bar's color bands; a scrollbar's thumb place is `position`.
Fields that hold `{"value": "..."}` are resolved from the named value at draw time.

"###,
    );

    element_reference(&mut out, model);

    out.push_str(
        r###"## Appendix: a small Python reader

Save this small script as `read_export.py` (it only uses the Python standard library) and run
`python3 read_export.py gui.json` to list the screens, or `python3 read_export.py gui.json
main-menu` to print every part and click area of one screen with absolute rectangles and
actions. It also ships beside this guide as `read_export.py`.

```python
"###,
    );
    out.push_str(include_str!("read_export.py"));
    out.push_str("```\n");
    out
}

fn element_reference(out: &mut String, model: &GuiExport) {
    let mut fields: BTreeMap<&'static str, Vec<&'static str>> = BTreeMap::new();
    for screen in model.screens.values() {
        for element in &screen.elements {
            collect_element_fields(element, &mut fields);
        }
    }
    out.push_str("Fields seen in this export's elements (JSON names):\n\n");
    for (kind, names) in fields {
        let _ = writeln!(out, "- `{kind}`: {}", names.join(", "));
    }
    out.push('\n');
}

fn collect_element_fields(
    element: &ExportElement,
    fields: &mut BTreeMap<&'static str, Vec<&'static str>>,
) {
    let entry = fields.entry(element_kind_name(&element.kind)).or_default();
    let mut record = |present: bool, name: &'static str| {
        if present && !entry.contains(&name) {
            entry.push(name);
        }
    };
    record(element.sprite.is_some(), "sprite");
    record(element.state.is_some(), "state");
    record(element.frame.is_some(), "frame");
    record(element.color.is_some(), "color");
    record(element.caption.is_some(), "caption");
    record(element.text.is_some(), "text");
    record(element.style.is_some(), "style");
    record(element.underline.is_some(), "underline");
    record(element.bold.is_some(), "bold");
    record(element.size.is_some(), "size");
    record(element.align.is_some(), "align");
    record(element.picture_kind.is_some(), "picture_kind");
    record(element.wrap.is_some(), "wrap");
    record(element.line_height.is_some(), "line_height");
    record(element.max_lines.is_some(), "max_lines");
    record(element.value.is_some(), "value");
    record(element.max_length.is_some(), "max_length");
    record(element.filter.is_some(), "filter");
    record(element.letter_case.is_some(), "letter_case");
    record(element.editable.is_some(), "editable");
    record(element.lines.is_some(), "lines");
    record(element.look.is_some(), "look");
    record(element.spaces.is_some(), "spaces");
    record(element.min.is_some(), "min");
    record(element.max.is_some(), "max");
    record(element.source.is_some(), "source");
    record(element.rows.is_some(), "rows");
    record(element.columns.is_some(), "columns");
    record(element.cell.is_some(), "cell");
    record(element.flow.is_some(), "flow");
    record(element.span.is_some(), "span");
    record(element.cell_height.is_some(), "cell_height");
    record(element.places.is_some(), "places");
    record(element.target.is_some(), "target");
    record(element.position.is_some(), "position");
    record(element.up.is_some(), "up");
    record(element.down.is_some(), "down");
    record(element.thumb.is_some(), "thumb");
    record(element.travel.is_some(), "travel");
    record(element.step.is_some(), "step");
    record(element.repeat.is_some(), "repeat");
    record(element.position.is_some(), "position");
    record(element.knob.is_some(), "knob");
    record(element.bar_background.is_some(), "bar_background");
    record(!element.bar_colors.is_empty(), "bar_colors");
    record(element.segments.is_some(), "segments");
    record(element.length.is_some(), "length");
    record(element.direction.is_some(), "direction");
    record(element.pose.is_some(), "pose");
    record(element.special.is_some(), "special");
    record(element.settings.is_some(), "settings");
    record(element.grow, "grow");
    record(element.in_front, "in_front");
}

fn element_kind_name(kind: &super::model::ExportElementKind) -> &'static str {
    use super::model::ExportElementKind as K;
    match kind {
        K::Image => "image",
        K::Fill => "fill",
        K::Button => "button",
        K::Area => "area",
        K::Label => "label",
        K::Edit => "edit",
        K::List => "list",
        K::Scrollbar => "scrollbar",
        K::Slider => "slider",
        K::Bar => "bar",
        K::Picture => "picture",
        K::Toggle => "toggle",
        K::Figure => "figure",
        K::Group => "group",
        K::Special => "special",
    }
}
